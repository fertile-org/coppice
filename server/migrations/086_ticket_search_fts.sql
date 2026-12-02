-- Ticket search: full-text over plan and comment bodies.
-- change_request stays out of the vector. ALTER rewrites rows without firing
-- UPDATE triggers. A body whose tsvector exceeds 1MB fails the insert, the
-- same Postgres limit knowledge search already has.

ALTER TABLE ticket_comments
    ADD COLUMN search_vector tsvector GENERATED ALWAYS AS (
        setweight(to_tsvector('simple'::regconfig, coppice_search_text(body)), 'B')
        || setweight(to_tsvector('english'::regconfig, coppice_search_text(body)), 'B')
    ) STORED;

CREATE INDEX ticket_comments_search_idx
    ON ticket_comments USING gin (search_vector);

ALTER TABLE ticket_plans
    ADD COLUMN search_vector tsvector GENERATED ALWAYS AS (
        setweight(to_tsvector('simple'::regconfig, coppice_search_text(body)), 'B')
        || setweight(to_tsvector('english'::regconfig, coppice_search_text(body)), 'B')
    ) STORED;

CREATE INDEX ticket_plans_search_idx
    ON ticket_plans USING gin (search_vector);
