CREATE EXTENSION IF NOT EXISTS pg_trgm;

-- Accounts belong to the instance, roles belong to each company.
CREATE TABLE members (
    id            BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    username      TEXT NOT NULL UNIQUE,
    password_hash TEXT NOT NULL,
    -- Creates companies. Grants no access to their content.
    is_owner      BOOLEAN NOT NULL,
    created_at    TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE TABLE sessions (
    token_hash BYTEA PRIMARY KEY,
    member_id  BIGINT NOT NULL REFERENCES members (id) ON DELETE CASCADE,
    expires_at TIMESTAMPTZ NOT NULL DEFAULT now() + INTERVAL '30 days'
);

CREATE TABLE companies (
    id   BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    name TEXT NOT NULL UNIQUE
);

CREATE TABLE company_members (
    company_id  BIGINT NOT NULL REFERENCES companies (id) ON DELETE CASCADE,
    member_id   BIGINT NOT NULL REFERENCES members (id) ON DELETE CASCADE,
    is_admin    BOOLEAN NOT NULL,
    joined_at   TIMESTAMPTZ NOT NULL DEFAULT now(),
    disabled_at TIMESTAMPTZ,
    PRIMARY KEY (company_id, member_id)
);

CREATE INDEX company_members_member ON company_members (member_id);

CREATE TABLE servers (
    id          BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    company_id  BIGINT NOT NULL REFERENCES companies (id) ON DELETE CASCADE,
    name        TEXT NOT NULL,
    -- Deleting only hides: history stays available for auditing.
    archived_at TIMESTAMPTZ,
    UNIQUE (company_id, name),
    UNIQUE (id, company_id)
);

CREATE TABLE server_members (
    server_id BIGINT NOT NULL REFERENCES servers (id) ON DELETE CASCADE,
    member_id BIGINT NOT NULL REFERENCES members (id) ON DELETE CASCADE,
    PRIMARY KEY (server_id, member_id)
);

CREATE INDEX server_members_member ON server_members (member_id);

-- Without a company the invite creates the instance owner.
CREATE TABLE invites (
    code_hash  BYTEA PRIMARY KEY,
    company_id BIGINT REFERENCES companies (id) ON DELETE CASCADE,
    server_id  BIGINT,
    is_admin   BOOLEAN NOT NULL,
    expires_at TIMESTAMPTZ NOT NULL DEFAULT now() + INTERVAL '7 days',
    used_at    TIMESTAMPTZ,
    FOREIGN KEY (server_id, company_id) REFERENCES servers (id, company_id) ON DELETE CASCADE
);

CREATE TABLE channels (
    id          BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    company_id  BIGINT NOT NULL REFERENCES companies (id) ON DELETE CASCADE,
    -- Empty only for direct messages.
    server_id   BIGINT,
    name        TEXT NOT NULL,
    kind        TEXT NOT NULL DEFAULT 'chat' CHECK (kind IN ('chat', 'forum', 'kanban')),
    private     BOOLEAN NOT NULL DEFAULT FALSE,
    -- "lowest id:highest id" of the two members of a direct message.
    dm_key      TEXT,
    archived_at TIMESTAMPTZ,
    -- The server of a channel is always one of its company.
    FOREIGN KEY (server_id, company_id) REFERENCES servers (id, company_id) ON DELETE CASCADE,
    UNIQUE (server_id, name),
    UNIQUE (company_id, dm_key),
    CONSTRAINT channels_dm CHECK ((dm_key IS NULL) = (server_id IS NOT NULL)),
    CONSTRAINT channels_dm_is_private CHECK (dm_key IS NULL OR private)
);

CREATE INDEX channels_company ON channels (company_id);

-- Members of private channels and direct messages.
CREATE TABLE channel_members (
    channel_id BIGINT NOT NULL REFERENCES channels (id) ON DELETE CASCADE,
    member_id  BIGINT NOT NULL REFERENCES members (id) ON DELETE CASCADE,
    PRIMARY KEY (channel_id, member_id)
);

CREATE INDEX channel_members_member ON channel_members (member_id);

CREATE TABLE board_columns (
    id         BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    channel_id BIGINT NOT NULL REFERENCES channels (id) ON DELETE CASCADE,
    name       TEXT NOT NULL
);

-- Forum topics and Kanban cards.
CREATE TABLE topics (
    id          BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    channel_id  BIGINT NOT NULL REFERENCES channels (id) ON DELETE CASCADE,
    title       TEXT NOT NULL,
    description TEXT NOT NULL DEFAULT '',
    -- Set only for Kanban cards. A column with cards cannot be deleted.
    column_id   BIGINT REFERENCES board_columns (id),
    assignee_id BIGINT REFERENCES members (id),
    created_by  BIGINT NOT NULL REFERENCES members (id),
    created_at  TIMESTAMPTZ NOT NULL DEFAULT now(),
    archived_at TIMESTAMPTZ
);

CREATE INDEX topics_channel ON topics (channel_id, id);

CREATE TABLE tags (
    id         BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    company_id BIGINT NOT NULL REFERENCES companies (id) ON DELETE CASCADE,
    name       TEXT NOT NULL,
    color      TEXT NOT NULL,
    UNIQUE (company_id, name)
);

CREATE TABLE topic_tags (
    topic_id BIGINT NOT NULL REFERENCES topics (id) ON DELETE CASCADE,
    tag_id   BIGINT NOT NULL REFERENCES tags (id) ON DELETE CASCADE,
    PRIMARY KEY (topic_id, tag_id)
);

-- Deleted messages keep their text for auditing, they are only hidden.
CREATE TABLE messages (
    id         BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    channel_id BIGINT NOT NULL REFERENCES channels (id),
    topic_id   BIGINT REFERENCES topics (id) ON DELETE CASCADE,
    -- A member, or a webhook identified by bot_name.
    author_id  BIGINT REFERENCES members (id),
    bot_name   TEXT,
    body       TEXT NOT NULL,
    reply_to   BIGINT REFERENCES messages (id),
    client_id  TEXT CHECK (char_length(client_id) BETWEEN 1 AND 64),
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    edited_at  TIMESTAMPTZ,
    deleted_at TIMESTAMPTZ,
    CONSTRAINT messages_author CHECK ((author_id IS NULL) <> (bot_name IS NULL)),
    CONSTRAINT messages_client_id UNIQUE (author_id, client_id)
);

CREATE INDEX messages_channel ON messages (channel_id, id DESC);
-- Channel history reads only loose messages: topic messages have their own index.
CREATE INDEX messages_loose ON messages (channel_id, id DESC) WHERE topic_id IS NULL;
CREATE INDEX messages_topic ON messages (topic_id, id DESC) WHERE topic_id IS NOT NULL;
CREATE INDEX messages_body_trgm ON messages USING gin (body gin_trgm_ops);

CREATE TABLE reactions (
    message_id BIGINT NOT NULL REFERENCES messages (id) ON DELETE CASCADE,
    member_id  BIGINT NOT NULL REFERENCES members (id) ON DELETE CASCADE,
    emoji      TEXT NOT NULL,
    PRIMARY KEY (message_id, member_id)
);

CREATE TABLE reads (
    channel_id   BIGINT NOT NULL REFERENCES channels (id) ON DELETE CASCADE,
    member_id    BIGINT NOT NULL REFERENCES members (id) ON DELETE CASCADE,
    last_read_id BIGINT NOT NULL,
    PRIMARY KEY (channel_id, member_id)
);

CREATE TABLE attachments (
    id          BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    uploader_id BIGINT NOT NULL REFERENCES members (id),
    -- Where it was uploaded to: it can only be posted there.
    channel_id  BIGINT NOT NULL REFERENCES channels (id) ON DELETE CASCADE,
    message_id  BIGINT REFERENCES messages (id) ON DELETE CASCADE,
    storage_key TEXT NOT NULL UNIQUE,
    file_name   TEXT NOT NULL,
    mime        TEXT NOT NULL,
    size        BIGINT NOT NULL,
    created_at  TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX attachments_message ON attachments (message_id);

CREATE TABLE announcements (
    id         BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    company_id BIGINT NOT NULL REFERENCES companies (id) ON DELETE CASCADE,
    author_id  BIGINT NOT NULL REFERENCES members (id),
    body       TEXT NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX announcements_company ON announcements (company_id, id DESC);

CREATE TABLE announcement_acks (
    announcement_id BIGINT NOT NULL REFERENCES announcements (id) ON DELETE CASCADE,
    member_id       BIGINT NOT NULL REFERENCES members (id) ON DELETE CASCADE,
    acked_at        TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (announcement_id, member_id)
);

CREATE TABLE webhooks (
    channel_id BIGINT PRIMARY KEY REFERENCES channels (id) ON DELETE CASCADE,
    token_hash BYTEA NOT NULL UNIQUE
);

-- No foreign keys: the log must survive whatever it describes.
-- Without a company the entry is about an account (login, password).
CREATE TABLE audit_log (
    id         BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    at         TIMESTAMPTZ NOT NULL DEFAULT now(),
    company_id BIGINT,
    actor      TEXT NOT NULL,
    action     TEXT NOT NULL,
    detail     TEXT NOT NULL DEFAULT ''
);

CREATE INDEX audit_log_company ON audit_log (company_id, id);

-- The single definition of who may see a channel. Being an admin grants nothing here.
CREATE FUNCTION can_see(p_channel BIGINT, p_member BIGINT) RETURNS BOOLEAN
LANGUAGE sql STABLE AS $$
    SELECT EXISTS (
        SELECT 1 FROM channels c
        JOIN company_members cm ON cm.company_id = c.company_id
             AND cm.member_id = p_member AND cm.disabled_at IS NULL
        WHERE c.id = p_channel AND c.archived_at IS NULL
          AND (c.server_id IS NULL OR EXISTS (
              SELECT 1 FROM servers s JOIN server_members sm ON sm.server_id = s.id
              WHERE s.id = c.server_id AND s.archived_at IS NULL AND sm.member_id = p_member))
          AND (NOT c.private OR EXISTS (
              SELECT 1 FROM channel_members m
              WHERE m.channel_id = c.id AND m.member_id = p_member)))
$$;
