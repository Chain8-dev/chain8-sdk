<!--
SPDX-FileCopyrightText: Copyright Logically Magic Inc. <hello@logicallymagic.com>
SPDX-FileCopyrightText: Copyright Hamid Jahanzad <Hamid@Jahanzad.com>
SPDX-FileCopyrightText: Copyright Contributors to the Chain8:SDK
SPDX-License-Identifier: Apache-2.0
-->

# Chain8:SDK

[![License: Apache 2.0](https://img.shields.io/badge/License-Apache_2.0-blue.svg)](LICENSE)

The shared client contract for settlement operators: canonical signed
operations and events, tenant-scoped journal persistence and validator vote
intent recovery.

## 1. Summary

`chain8` encodes operations and committed event payloads, verifies them against
a trusted public key and expected scope, and provides the shared journal
primitives used by the Chain8 services. It is a contract library, not a
running service. The node journal also records validator vote intents for
restart recovery.

## 2. Motivation

Every participant must agree on the exact bytes a signature covers. A message
that differs by one field, one tenant or one appended byte must not verify.
Services also need one consistent way to append a domain event, its audit
intent and its outbox intent under forced tenant isolation, without each
service inventing its own schema or transaction order. Validators need a
durable vote position so a restart cannot authorize a conflicting vote.

## 3. Architecture & High-Level Design

```mermaid
graph TD
    subgraph clients["Settlement clients"]
        APP["Applications and workers"]
        NODE["Chain8:Node"]
        ISS["Chain8:Issuer"]
        RES["Chain8:Reserve"]
        REG["Chain8:Regulatory"]
    end
    subgraph sdk["Chain8:SDK"]
        WIRE["Action, Command, Event, Scope<br/>canonical bytes and verification"]
        JOURNAL["Owner, Entry, Append<br/>journal, audit and outbox"]
        VOTES["Validator, Intent<br/>vote intent and lock recovery"]
    end
    subgraph storage["PostgreSQL 18"]
        SVC["node, issuer, reserve, regulatory<br/>one schema per owner"]
        RLS["FORCE RLS<br/>tenant policy"]
    end
    APP -->|"typed command or event"| WIRE
    NODE & ISS & RES & REG -->|"signed contract"| WIRE
    NODE & ISS & RES & REG -->|"Owner::append"| JOURNAL
    NODE -->|"Validator::recover and record"| VOTES
    JOURNAL -->|"checked tenant tx"| RLS
    VOTES -->|"checked tenant tx"| RLS
    RLS -->|"own schema only"| SVC
```

The SDK is consumed as the tag-pinned `chain8` facade. Its current local tree
is the source of truth for the contract until the `chain8-v1.0.0` Git tag is
published; services must not use path dependencies or patch overrides.

## 4. Key Traits and Data Structures

- `Action` and `Command` - the asset-generic operation contract, including
  admit, deny, freeze, suspend, snapshot, mint, transfer, redeem, account
  close, day close and valuation.
- `Event` - a committed event envelope binding tenant, asset, height, root and
  operation to a stable event identity.
- `Scope` - expected chain, environment and asset for verification.
- `Wire` - canonical encoding and verification against a trusted public key.
- `journal::Owner` - the closed set of schema owners: node, issuer, reserve
  and regulatory.
- `journal::Entry` and `Append` - a stable event identity with actor, type and
  JSON object payload; the result is inserted, replayed or conflict.
- `journal::Validator` and `Intent` - a signer reference, block identity and
  consensus position with recover and compare-and-append operations.

## 5. Rationale, Trade-offs, and Alternatives

- **One domain-tagged byte encoding over ad hoc JSON.** Signatures cover the
  exact canonical tuple, including the domain string, so a payload cannot be
  reinterpreted under another purpose.
- **Verification against a caller-supplied trusted key.** A key embedded in the
  message is an attacker-controlled input. The caller supplies the expected
  public key and scope, and the SDK rejects noncanonical bytes and trailing
  data.
- **Closed owner enum over a caller-supplied schema string.** The schema name
  is never interpolated from a request. The enum renders only four known schema
  identifiers, preventing identifier injection and accidental cross-schema
  access.
- **Stable event identity over insert-only logs.** Exact retries are safe,
  while different bytes under the same identity are a conflict rather than a
  silent second event.
- **Durable vote intent before signing.** A crash between intent and signature
  leaves a recoverable position. The cost is a database write per vote; the
  benefit is no conflicting vote after restart.
- **Rejected:** path dependencies or patch overrides for integration, a
  request-supplied key, a request-supplied schema name, and treating a failed
  journal write as an empty history.

## 6. Internal Implementation & Invariants

- Operation variant indexes are append-only. Action tags 7 through 10 denote
  denial, account closure, day close and valuation at a pinned close; existing
  tags are not renumbered.
- `Action` is asset-generic and always names its asset. There is no branch on
  a hardcoded asset code.
- Verification rejects a payload above 1 MiB, a wrong domain, a wrong scope,
  a noncanonical or trailing-byte encoding, and a signature that does not verify.
- The journal starts a checked tenant transaction, awaits
  `set_tenant_context`, verifies `sentin8_current_env_id()` matches the
  requested tenant, and writes journal, audit and outbox in one statement
  chain. A duplicate with identical actor, type and payload is a replay; a
  difference is a conflict.
- Validator recovery and record run under a transaction advisory lock keyed by
  tenant, chain and validator. A different block at the same height, round and
  step is refused, a stale position is refused and an epoch change inside one
  height is refused. Storage enforces order and uniqueness, not prevote quorum
  validity; the validator must validate a quorum proof before advancing a lock.
- The SDK contains no private key and no unsafe block.

Build and test through the group wrappers: `make build`, `make test`,
`make test-sdk`. `make test-journal` runs the ignored PostgreSQL integration
test in a disposable network-disabled container with Docker, `jq`, the local
PostgreSQL image and the sibling platform CLI helper SQL available.

## 7. Unresolved Questions / Future Designs

- The `chain8-v1.0.0` facade tag is not yet published, so service crates cannot
  consume the contract through the required tag-pinned dependency.
- The SDK contains the wire structures as a separate copy from the node's
  current types; the golden transfer fixture is the compatibility check until
  both share one source through the published facade.
- Which key reference interface binds a validator identity to a specific
  external signer, and how are key rotations and revocation coordinated across
  validators?
- Which additional journal queries are required for operational reporting
  without exposing payloads to another service?