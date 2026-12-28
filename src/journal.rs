// SPDX-FileCopyrightText: Copyright Logically Magic Inc. <hello@logicallymagic.com>
// SPDX-FileCopyrightText: Copyright Hamid Jahanzad <Hamid@Jahanzad.com>
// SPDX-FileCopyrightText: Copyright Contributors to the Chain8:SDK
// SPDX-License-Identifier: Apache-2.0

//! Service-owned journal, audit and outbox from DESIGN.md.
use serde_json::Value;
use sqlx::{Error, PgPool};
use uuid::Uuid;

/// Schema comes only from the owning binary, not a request parameter.
#[derive(Clone, Copy)]
pub enum Owner {
    Node,
    Issuer,
    Reserve,
    Regulatory,
}

/// Event with stable identity and the actor authorized by the owner.
pub struct Entry {
    pub id: Uuid,
    pub actor: Uuid,
    pub kind: String,
    pub payload: Value,
}

/// An exact retry is a success, while an identity collision is not.
#[derive(Debug, PartialEq, Eq)]
pub enum Append {
    Inserted,
    Replayed,
    Conflict,
}

impl Owner {
    fn schema(self) -> &'static str {
        match self {
            Self::Node => "node",
            Self::Issuer => "issuer",
            Self::Reserve => "reserve",
            Self::Regulatory => "regulatory",
        }
    }

    /// Registration SQL rendered from a closed set of identifiers.
    pub fn ddl(self) -> String {
        let mut ddl = include_str!("journal.sql").replace("__owner__", self.schema());
        if matches!(self, Self::Node) {
            ddl.push_str(include_str!("votes.sql"));
        }
        ddl
    }

    /// Use the owner's capped platform pool, after authorization and mapping resolution.
    pub async fn append(self, pool: &PgPool, env: Uuid, entry: &Entry) -> Result<Append, Error> {
        if env.is_nil() || entry.id.is_nil() || entry.actor.is_nil() || !entry.payload.is_object() {
            return Err(Error::Protocol(
                "invalid journal identity or payload".into(),
            ));
        }
        let mut tx = tenant(pool, env).await?;
        let schema = self.schema();
        let sql = format!(
            "WITH added AS (
            INSERT INTO {schema}.journal (env_id,event_id,actor_id,event_type,payload)
            VALUES ($1,$2,$3,$4,$5) ON CONFLICT (env_id,event_id) DO NOTHING
            RETURNING env_id,event_id,actor_id
        ), audited AS (
            INSERT INTO {schema}.audit_journal (env_id,event_id,actor_id)
            SELECT env_id,event_id,actor_id FROM added RETURNING env_id,event_id
        ) INSERT INTO {schema}.outbox (env_id,event_id) SELECT env_id,event_id FROM audited"
        );
        let inserted = sqlx::query(&sql)
            .bind(env)
            .bind(entry.id)
            .bind(entry.actor)
            .bind(&entry.kind)
            .bind(&entry.payload)
            .execute(&mut *tx)
            .await?
            .rows_affected();
        let result = if inserted == 1 {
            Append::Inserted
        } else {
            let check = format!(
                "SELECT actor_id=$3 AND event_type=$4 AND payload=$5 FROM {schema}.journal WHERE env_id=$1 AND event_id=$2"
            );
            let same: bool = sqlx::query_scalar(&check)
                .bind(env)
                .bind(entry.id)
                .bind(entry.actor)
                .bind(&entry.kind)
                .bind(&entry.payload)
                .fetch_one(&mut *tx)
                .await?;
            if same {
                Append::Replayed
            } else {
                Append::Conflict
            }
        };
        tx.commit().await?;
        Ok(result)
    }
}

async fn tenant(pool: &PgPool, env: Uuid) -> Result<sqlx::Transaction<'_, sqlx::Postgres>, Error> {
    if env.is_nil() {
        return Err(Error::Protocol("missing tenant".into()));
    }
    let mut tx = pool.begin().await?;
    sentin8::shell::set_tenant_context(&mut tx, env).await;
    let actual: Option<Uuid> = sqlx::query_scalar("SELECT sentin8_current_env_id()")
        .fetch_one(&mut *tx)
        .await?;
    if actual != Some(env) {
        return Err(Error::Protocol("tenant mismatch".into()));
    }
    Ok(tx)
}

/// A stable signer reference, not a private key.
pub struct Validator {
    pub env: Uuid,
    pub chain: i64,
    pub validator: i64,
}

/// Block identity and consensus position of an externally validated vote.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Intent {
    pub height: i64,
    pub round: i64,
    pub precommit: bool,
    pub epoch: i64,
    pub block: [u8; 32],
}

impl Intent {
    fn position(self) -> (i64, i64, bool) {
        (self.height, self.round, self.precommit)
    }
}

impl Validator {
    async fn latest(
        &self,
        tx: &mut sqlx::PgConnection,
        locks_only: bool,
    ) -> Result<Option<Intent>, Error> {
        let row: Option<(i64,i64,bool,i64,Vec<u8>)> = sqlx::query_as("SELECT height,round,precommit,epoch,block_id FROM node.vote_intents WHERE env_id=$1 AND chain_id=$2 AND validator_id=$3 AND (NOT $4 OR precommit) ORDER BY height DESC, round DESC, precommit DESC LIMIT 1")
            .bind(self.env).bind(self.chain).bind(self.validator).bind(locks_only).fetch_optional(tx).await?;
        row.map(|(height, round, precommit, epoch, bytes)| {
            Ok(Intent {
                height,
                round,
                precommit,
                epoch,
                block: bytes
                    .try_into()
                    .map_err(|_| Error::Protocol("invalid vote identity".into()))?,
            })
        })
        .transpose()
    }

    async fn locked<'a>(
        &self,
        pool: &'a PgPool,
    ) -> Result<sqlx::Transaction<'a, sqlx::Postgres>, Error> {
        let mut tx = tenant(pool, self.env).await?;
        sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1,0))")
            .bind(format!(
                "chain8:node:vote:{}:{}:{}",
                self.env, self.chain, self.validator
            ))
            .execute(&mut *tx)
            .await?;
        Ok(tx)
    }

    /// Restore the last position and the latest precommit at that height together.
    pub async fn recover(&self, pool: &PgPool) -> Result<(Option<Intent>, Option<Intent>), Error> {
        let mut tx = self.locked(pool).await?;
        let tip = self.latest(&mut tx, false).await?;
        let lock = self
            .latest(&mut tx, true)
            .await?
            .filter(|vote| Some(vote.height) == tip.map(|item| item.height));
        tx.commit().await?;
        Ok((tip, lock))
    }

    /// Commit before signing. Only an identical retry may reuse a position.
    pub async fn record(
        &self,
        pool: &PgPool,
        expected: Option<Intent>,
        vote: Intent,
    ) -> Result<Append, Error> {
        let mut tx = self.locked(pool).await?;
        let tip = self.latest(&mut tx, false).await?;
        let result = if tip == Some(vote) {
            Append::Replayed
        } else if tip != expected
            || tip.is_some_and(|last| {
                last.position() >= vote.position()
                    || last.epoch > vote.epoch
                    || (last.height == vote.height && last.epoch != vote.epoch)
            })
        {
            Append::Conflict
        } else {
            sqlx::query("INSERT INTO node.vote_intents(env_id,chain_id,validator_id,height,round,precommit,epoch,block_id) VALUES ($1,$2,$3,$4,$5,$6,$7,$8)")
                .bind(self.env).bind(self.chain).bind(self.validator).bind(vote.height).bind(vote.round).bind(vote.precommit).bind(vote.epoch).bind(vote.block.as_slice()).execute(&mut *tx).await?;
            Append::Inserted
        };
        tx.commit().await?;
        Ok(result)
    }
}

/// A journal event summary without its payload.
#[derive(Clone, Debug, PartialEq, Eq, sqlx::FromRow)]
pub struct Summary {
    pub id: Uuid,
    pub actor: Uuid,
    pub kind: String,
    pub recorded: bool,
}

impl Owner {
    /// List recent event summaries for one tenant, newest first, without payloads.
    pub async fn recent(
        self,
        pool: &PgPool,
        env: Uuid,
        limit: i64,
    ) -> Result<Vec<Summary>, Error> {
        if limit <= 0 || limit > 500 {
            return Err(Error::Protocol("limit out of range".into()));
        }
        let mut tx = tenant(pool, env).await?;
        let schema = self.schema();
        let sql = format!(
            "SELECT event_id AS id, actor_id AS actor, event_type AS kind, true AS recorded \
             FROM {schema}.journal WHERE env_id = $1 ORDER BY recorded_at DESC, event_id DESC LIMIT $2"
        );
        let rows: Vec<Summary> = sqlx::query_as(&sql)
            .bind(env)
            .bind(limit)
            .fetch_all(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(rows)
    }

    /// Count outbox rows not yet relayed for one tenant.
    pub async fn pending_outbox(self, pool: &PgPool, env: Uuid) -> Result<i64, Error> {
        let mut tx = tenant(pool, env).await?;
        let schema = self.schema();
        let sql = format!(
            "SELECT count(*)::int8 FROM {schema}.outbox WHERE env_id = $1 AND relayed_at IS NULL"
        );
        let pending: i64 = sqlx::query_scalar(&sql)
            .bind(env)
            .fetch_one(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(pending)
    }
}
