ALTER TABLE public.worker_heartbeat ADD COLUMN openai_model text;
GRANT UPDATE (openai_model) ON public.worker_heartbeat TO csh_app;
