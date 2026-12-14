CREATE TABLE IF NOT EXISTS volunteer_reports (
    id UUID PRIMARY KEY,
    local_id TEXT NOT NULL UNIQUE,
    region_id TEXT NOT NULL,
    lat DOUBLE PRECISION NOT NULL,
    lng DOUBLE PRECISION NOT NULL,
    category TEXT NOT NULL,
    note TEXT NOT NULL DEFAULT '',
    status TEXT NOT NULL DEFAULT 'unverified_volunteer',
    reported_at TIMESTAMPTZ NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

CREATE INDEX IF NOT EXISTS idx_volunteer_reports_region_reported_at
    ON volunteer_reports (region_id, reported_at DESC);

CREATE TABLE IF NOT EXISTS evacuation_sites (
    id UUID PRIMARY KEY,
    region_id TEXT NOT NULL,
    proposal JSONB NOT NULL,
    status TEXT NOT NULL DEFAULT 'pending' CHECK (status IN ('pending', 'verified', 'revoked')),
    valid_until TIMESTAMPTZ,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

CREATE INDEX IF NOT EXISTS idx_evacuation_sites_region_status
    ON evacuation_sites (region_id, status, created_at DESC);

CREATE TABLE IF NOT EXISTS hazard_snapshots (
    region_id TEXT PRIMARY KEY,
    snapshot_id TEXT NOT NULL,
    generated_at TIMESTAMPTZ NOT NULL,
    payload JSONB NOT NULL,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

CREATE TABLE IF NOT EXISTS magma_tokens (
    app_id TEXT PRIMARY KEY,
    token TEXT NOT NULL,
    token_type TEXT NOT NULL DEFAULT 'Bearer',
    expired_at TIMESTAMPTZ NOT NULL,
    backoff_until TIMESTAMPTZ,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
);
CREATE TABLE IF NOT EXISTS magma_catalog (
    singleton BOOLEAN PRIMARY KEY CHECK (singleton),
    fetched_at TIMESTAMPTZ NOT NULL,
    volcanoes JSONB NOT NULL CHECK (jsonb_array_length(volcanoes) > 0)
);

CREATE TABLE IF NOT EXISTS magma_login_window (
    app_id TEXT PRIMARY KEY,
    next_login TIMESTAMPTZ NOT NULL
);
