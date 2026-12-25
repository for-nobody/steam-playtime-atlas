-- Keep legacy settings intact. This singleton contains no user content.
-- object table interface_settings
CREATE TABLE interface_settings (
    singleton INTEGER PRIMARY KEY CHECK (singleton=1),
    ask INTEGER NOT NULL CHECK (ask IN (0,1)),
    hint_seen INTEGER NOT NULL CHECK (hint_seen IN (0,1)),
    theme INTEGER NOT NULL CHECK (theme BETWEEN 0 AND 2),
    accent INTEGER NOT NULL CHECK (accent BETWEEN 0 AND 16777215),
    glow INTEGER NOT NULL CHECK (glow BETWEEN 0 AND 100),
    shield INTEGER NOT NULL CHECK (shield BETWEEN 0 AND 2),
    motion INTEGER NOT NULL CHECK (motion IN (0,1)),
    parallax INTEGER NOT NULL CHECK (parallax IN (0,1))
) STRICT;
