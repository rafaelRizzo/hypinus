-- How many people fit in a room. Empty: as many as the room server allows.
ALTER TABLE channels ADD COLUMN user_limit INT CHECK (user_limit BETWEEN 2 AND 25);
