<!--
SPDX-FileCopyrightText: Copyright Logically Magic Inc. <hello@logicallymagic.com>
SPDX-FileCopyrightText: Copyright Hamid Jahanzad <Hamid@Jahanzad.com>
SPDX-FileCopyrightText: Copyright Contributors to the Chain8:SDK
SPDX-License-Identifier: Apache-2.0
-->

# Chain8:SDK - the settlement client contract

The shared client contract for settlement operators: canonical signed operations and events, tenant-scoped service journals and validator vote-intent persistence. It provides wire and storage primitives, not a running service.

## Use cases

- **Operation encoding** - serialize a command or event with its domain and scope so a signature authenticates the complete action.
- **Verification** - reject changed amounts, destinations, tenants, assets, sequences or trailing bytes before accepting a message.
- **Service journaling** - append domain, audit and outbox intent for one owner schema and tenant in one transaction.
- **Vote recovery** - recover the latest validator vote and precommit lock, then compare and append before signing.

## Invariants

- Canonical bytes are domain separated and append-only by operation variant.
- A replay of the same tenant event identity returns the existing result; different bytes conflict.
- Storage enforces vote order and uniqueness, not consensus quorum validity.
- A signer cannot write a conflicting intent after a restart.

## Full documentation

See [architecture](https://github.com/Chain8-dev/chain8-sdk/blob/main/README.md), [detailed design](DESIGN.md), [business requirements](BUSINESS.md) and the [security model](SECURITY.md).
