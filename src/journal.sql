-- SPDX-FileCopyrightText: Copyright Logically Magic Inc. <hello@logicallymagic.com>
-- SPDX-FileCopyrightText: Copyright Hamid Jahanzad <Hamid@Jahanzad.com>
-- SPDX-FileCopyrightText: Copyright Contributors to the Chain8:SDK
-- SPDX-License-Identifier: Apache-2.0

CREATE SCHEMA IF NOT EXISTS __owner__;
CREATE TABLE IF NOT EXISTS __owner__.journal (
    env_id uuid NOT NULL,
    event_id uuid NOT NULL,
    event_type text NOT NULL CHECK (event_type ~ '^chain8:__owner__:[a-z0-9_-]+:[a-z0-9_-]+$'),
    actor_id uuid NOT NULL,
    payload jsonb NOT NULL CHECK (jsonb_typeof(payload) = 'object'),
    recorded_at timestamptz NOT NULL DEFAULT transaction_timestamp(),
    PRIMARY KEY (env_id, event_id)
);
CREATE TABLE IF NOT EXISTS __owner__.audit_journal (
    env_id uuid NOT NULL,
    event_id uuid NOT NULL,
    actor_id uuid NOT NULL,
    recorded_at timestamptz NOT NULL DEFAULT transaction_timestamp(),
    PRIMARY KEY (env_id, event_id),
    FOREIGN KEY (env_id, event_id) REFERENCES __owner__.journal
);
CREATE TABLE IF NOT EXISTS __owner__.outbox (
    env_id uuid NOT NULL,
    event_id uuid NOT NULL,
    relayed_at timestamptz,
    PRIMARY KEY (env_id, event_id),
    FOREIGN KEY (env_id, event_id) REFERENCES __owner__.journal
);
ALTER TABLE __owner__.journal ENABLE ROW LEVEL SECURITY;
ALTER TABLE __owner__.journal FORCE ROW LEVEL SECURITY;
ALTER TABLE __owner__.audit_journal ENABLE ROW LEVEL SECURITY;
ALTER TABLE __owner__.audit_journal FORCE ROW LEVEL SECURITY;
ALTER TABLE __owner__.outbox ENABLE ROW LEVEL SECURITY;
ALTER TABLE __owner__.outbox FORCE ROW LEVEL SECURITY;
DO $$
DECLARE
    target text;
BEGIN
    FOREACH target IN ARRAY ARRAY['journal','audit_journal','outbox'] LOOP
        IF NOT EXISTS (SELECT FROM pg_policies WHERE schemaname = '__owner__' AND tablename = target AND policyname = 'tenant') THEN
            EXECUTE format('CREATE POLICY tenant ON __owner__.%I USING (env_id = sentin8_current_env_id()) WITH CHECK (env_id = sentin8_current_env_id())', target);
        END IF;
    END LOOP;
END $$;
GRANT USAGE ON SCHEMA __owner__ TO chain8___owner___service;
GRANT SELECT, INSERT ON __owner__.journal, __owner__.audit_journal, __owner__.outbox TO chain8___owner___service;
GRANT UPDATE (relayed_at) ON __owner__.outbox TO chain8___owner___service;