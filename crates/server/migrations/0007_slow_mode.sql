-- Seconds each member waits between messages in a channel. Zero: no slow mode.
ALTER TABLE channels
    ADD COLUMN slow_seconds INT NOT NULL DEFAULT 0 CHECK (slow_seconds BETWEEN 0 AND 3600);
