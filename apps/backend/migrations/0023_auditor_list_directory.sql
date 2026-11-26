-- A discovery cache of public list references seen at finalized blocks. The contract
-- remains authoritative when a specialist selects a revision for their offer.
CREATE TABLE public.auditor_list_directory (
    deployment text NOT NULL,
    publisher text NOT NULL,
    list_id text NOT NULL,
    revision numeric(20,0) NOT NULL CHECK (revision > 0),
    name text NOT NULL,
    member_count integer NOT NULL CHECK (member_count BETWEEN 1 AND 128),
    PRIMARY KEY (deployment, publisher, list_id)
);
GRANT SELECT, INSERT, UPDATE ON public.auditor_list_directory TO csh_app;
