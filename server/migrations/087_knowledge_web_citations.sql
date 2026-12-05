-- Web URL citations on knowledge revisions (separate from code-path citations).
CREATE TABLE knowledge_web_citations (
    id VARCHAR(36) PRIMARY KEY,
    revision_id VARCHAR(36) NOT NULL REFERENCES knowledge_revisions(id) ON DELETE CASCADE,
    url TEXT NOT NULL,
    retrieved_at TIMESTAMPTZ NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    UNIQUE (revision_id, url),
    CONSTRAINT knowledge_web_citations_url_len CHECK (char_length(url) <= 512)
);
CREATE INDEX knowledge_web_citations_revision_idx ON knowledge_web_citations(revision_id);
