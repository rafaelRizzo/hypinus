-- Rooms: channels where members talk and share their screen.
ALTER TABLE channels DROP CONSTRAINT channels_kind_check;
ALTER TABLE channels ADD CONSTRAINT channels_kind_check
    CHECK (kind IN ('chat', 'forum', 'kanban', 'voice'));
