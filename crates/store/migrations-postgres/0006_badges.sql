-- Whether a monitor's badges (`/badge/<id>/...`) are served without a login.
-- Off unless chosen, so no monitor name becomes public by default.
ALTER TABLE monitors ADD COLUMN badges BOOLEAN NOT NULL DEFAULT false;
