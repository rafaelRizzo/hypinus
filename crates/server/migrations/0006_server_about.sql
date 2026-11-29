-- What a server is for and its rules. Empty when nobody wrote them.
ALTER TABLE servers
    ADD COLUMN description TEXT NOT NULL DEFAULT '',
    ADD COLUMN rules TEXT NOT NULL DEFAULT '';
