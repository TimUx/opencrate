-- SPDX-License-Identifier: GPL-3.0-or-later
-- Energy level 1–10 per track (approved 2026-12-05): estimated by the analysis when empty,
-- editable by hand; NULL = unknown.
ALTER TABLE tracks ADD COLUMN energy INTEGER CHECK (energy BETWEEN 1 AND 10);
