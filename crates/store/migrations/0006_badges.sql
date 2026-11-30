-- Whether a monitor's badges (`/badge/<id>/...`) are served without a login.
-- Off unless chosen, so no monitor name becomes public by default.
ALTER TABLE monitors ADD COLUMN badges INTEGER NOT NULL DEFAULT 0 CHECK (badges IN (0, 1));
