// SPDX-FileCopyrightText: Copyright Logically Magic Inc. <hello@logicallymagic.com>
// SPDX-FileCopyrightText: Copyright Hamid Jahanzad <Hamid@Jahanzad.com>
// SPDX-FileCopyrightText: Copyright Contributors to the Chain8:SDK
// SPDX-License-Identifier: Apache-2.0

use chain8::journal::{Append, Entry, Intent, Owner, Validator};
use sqlx::postgres::PgPoolOptions;
use uuid::Uuid;

#[tokio::test]
#[ignore = "requires a disposable PostgreSQL cluster with platform public helpers"]
async fn isolated_journal() -> Result<(), sqlx::Error> {
    assert_eq!(
        std::env::var("CHAIN8_DISPOSABLE_DB").as_deref(),
        Ok("journal-test")
    );
    let pool = PgPoolOptions::new()
        .max_connections(1)
        .connect("postgresql:///chain8_journal_test?host=/var/run/postgresql&user=postgres")
        .await?;
    for (owner, schema) in [
        (Owner::Node, "node"),
        (Owner::Reserve, "reserve"),
        (Owner::Issuer, "issuer"),
        (Owner::Regulatory, "regulatory"),
    ] {
        sqlx::raw_sql(&format!(
            "CREATE ROLE chain8_{schema}_service NOLOGIN NOBYPASSRLS"
        ))
        .execute(&pool)
        .await?;
        sqlx::raw_sql(&owner.ddl()).execute(&pool).await?;
        sqlx::raw_sql(&owner.ddl()).execute(&pool).await?;
    }
    sqlx::raw_sql("ALTER TABLE node.outbox ADD CHECK (event_id <> '00000000-0000-0000-0000-000000000004'); SET ROLE chain8_node_service").execute(&pool).await?;
    let first = Uuid::from_u128(1);
    let second = Uuid::from_u128(2);
    let mut entry = Entry {
        id: Uuid::from_u128(3),
        actor: first,
        kind: "chain8:node:block:committed".into(),
        payload: serde_json::json!({"height": 1}),
    };
    assert_eq!(
        Owner::Node.append(&pool, first, &entry).await?,
        Append::Inserted
    );
    assert_eq!(
        Owner::Node.append(&pool, first, &entry).await?,
        Append::Replayed
    );
    entry.payload["height"] = 2.into();
    assert_eq!(
        Owner::Node.append(&pool, first, &entry).await?,
        Append::Conflict
    );
    assert_eq!(
        Owner::Node.append(&pool, second, &entry).await?,
        Append::Inserted
    );
    entry.id = Uuid::from_u128(4);
    let failure = Owner::Node.append(&pool, first, &entry).await.unwrap_err();
    assert_eq!(
        failure.as_database_error().unwrap().code().as_deref(),
        Some("23514")
    );
    let mut tx = pool.begin().await?;
    sentin8::shell::set_tenant_context(&mut tx, first).await;
    for table in ["journal", "audit_journal", "outbox"] {
        let rows: Vec<Uuid> = sqlx::query_scalar(&format!("SELECT env_id FROM node.{table}"))
            .fetch_all(&mut *tx)
            .await?;
        assert_eq!(rows, vec![first]);
    }
    let denied = sqlx::query("INSERT INTO node.outbox(env_id,event_id) VALUES ($1,$2)")
        .bind(second)
        .bind(Uuid::from_u128(5))
        .execute(&mut *tx)
        .await
        .unwrap_err();
    assert_eq!(
        denied.as_database_error().unwrap().code().as_deref(),
        Some("42501")
    );
    tx.rollback().await?;
    let validator = Validator {
        env: first,
        chain: 1,
        validator: 1,
    };
    let lock = Intent {
        height: 1,
        round: 0,
        precommit: true,
        epoch: 1,
        block: [1; 32],
    };
    assert_eq!(validator.record(&pool, None, lock).await?, Append::Inserted);
    pool.close().await;
    let pool = PgPoolOptions::new()
        .max_connections(1)
        .connect("postgresql:///chain8_journal_test?host=/var/run/postgresql&user=postgres")
        .await?;
    sqlx::query("SET ROLE chain8_node_service")
        .execute(&pool)
        .await?;
    assert_eq!(validator.recover(&pool).await?, (Some(lock), Some(lock)));
    assert_eq!(validator.record(&pool, None, lock).await?, Append::Replayed);
    assert_eq!(
        validator
            .record(
                &pool,
                Some(lock),
                Intent {
                    block: [2; 32],
                    ..lock
                }
            )
            .await?,
        Append::Conflict
    );
    let next = Intent {
        round: 1,
        precommit: false,
        ..lock
    };
    assert_eq!(validator.record(&pool, None, next).await?, Append::Conflict);
    assert_eq!(
        validator.record(&pool, Some(lock), next).await?,
        Append::Inserted
    );
    assert_eq!(validator.recover(&pool).await?, (Some(next), Some(lock)));
    Ok(())
}
