CREATE TABLE public.worker_heartbeat (
    id smallint PRIMARY KEY CHECK (id = 1),
    last_seen_at timestamptz
);

INSERT INTO public.worker_heartbeat (id) VALUES (1);

GRANT SELECT ON public._sqlx_migrations, public.worker_heartbeat TO csh_app;
GRANT UPDATE (last_seen_at) ON public.worker_heartbeat TO csh_app;
