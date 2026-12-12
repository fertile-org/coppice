-- Same-board dependency links. Board equality is enforced in DependencyService.
CREATE TABLE ticket_dependencies (
    ticket_id VARCHAR(36) NOT NULL REFERENCES tickets(id) ON DELETE CASCADE,
    depends_on_ticket_id VARCHAR(36) NOT NULL REFERENCES tickets(id) ON DELETE CASCADE,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (ticket_id, depends_on_ticket_id),
    CONSTRAINT ticket_dependencies_no_self CHECK (ticket_id <> depends_on_ticket_id)
);

CREATE INDEX ticket_dependencies_depends_on_idx
    ON ticket_dependencies (depends_on_ticket_id);
