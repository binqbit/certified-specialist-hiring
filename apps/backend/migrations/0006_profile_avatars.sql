CREATE TABLE public.profile_avatars (
    actor_id text PRIMARY KEY,
    digest text NOT NULL CHECK (digest ~ '^[0-9a-f]{64}$'),
    image bytea NOT NULL CHECK (octet_length(image) BETWEEN 1 AND 524288)
);

CREATE VIEW public.profile_avatar_urls AS
    SELECT actor_id, '/api/avatars/' || actor_id || '/' || digest AS avatar_url
    FROM public.profile_avatars;

GRANT SELECT, INSERT, DELETE ON public.profile_avatars TO csh_app;
GRANT UPDATE (digest, image) ON public.profile_avatars TO csh_app;
GRANT SELECT ON public.profile_avatar_urls TO csh_app;
