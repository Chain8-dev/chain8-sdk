-- SPDX-FileCopyrightText: Copyright Logically Magic Inc. <hello@logicallymagic.com>
-- SPDX-FileCopyrightText: Copyright Hamid Jahanzad <Hamid@Jahanzad.com>
-- SPDX-FileCopyrightText: Copyright Contributors to the Chain8:SDK
-- SPDX-License-Identifier: Apache-2.0

CREATE TABLE IF NOT EXISTS node.vote_intents (
    env_id uuid NOT NULL,
    chain_id bigint NOT NULL CHECK (chain_id > 0),
    validator_id bigint NOT NULL CHECK (validator_id > 0),
    height bigint NOT NULL CHECK (height > 0),
    round bigint NOT NULL CHECK (round >= 0),
    precommit boolean NOT NULL,
    epoch bigint NOT NULL CHECK (epoch > 0),
    block_id bytea NOT NULL CHECK (octet_length(block_id) = 32),
    PRIMARY KEY (env_id,chain_id,validator_id,height,round,precommit)
);
ALTER TABLE node.vote_intents ENABLE ROW LEVEL SECURITY;
ALTER TABLE node.vote_intents FORCE ROW LEVEL SECURITY;
DO $$
BEGIN
    IF NOT EXISTS (SELECT FROM pg_policies WHERE schemaname='node' AND tablename='vote_intents' AND policyname='tenant') THEN
        CREATE POLICY tenant ON node.vote_intents USING (env_id = sentin8_current_env_id()) WITH CHECK (env_id = sentin8_current_env_id());
    END IF;
END $$;
GRANT SELECT, INSERT ON node.vote_intents TO chain8_node_service;