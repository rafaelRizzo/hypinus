-- The picture a member chose, as an object in storage.
ALTER TABLE members ADD COLUMN avatar_key TEXT;

-- Pinned messages stay at hand in their conversation.
ALTER TABLE messages ADD COLUMN pinned_at TIMESTAMPTZ;
CREATE INDEX messages_pinned ON messages (channel_id, pinned_at DESC) WHERE pinned_at IS NOT NULL;
