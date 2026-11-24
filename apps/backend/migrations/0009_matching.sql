-- Terms are immutable snapshots of the offer/brief revision. Older invitations
-- keep their original requirements when an owner edits the live listing.
CREATE TABLE public.market_offer_terms (
    offer_id text NOT NULL REFERENCES public.market_offers(id),
    revision integer NOT NULL CHECK (revision > 0),
    specialty text NOT NULL,
    hourly_rate_micro_ccd bigint NOT NULL CHECK (hourly_rate_micro_ccd BETWEEN 1 AND 9007199254740991),
    deadline_rates jsonb NOT NULL CHECK (jsonb_typeof(deadline_rates) = 'array'),
    evidence jsonb NOT NULL CHECK (jsonb_typeof(evidence) = 'array'),
    PRIMARY KEY (offer_id,revision)
);
INSERT INTO public.market_offer_terms
SELECT id, revision, specialty, hourly_rate_micro_ccd, '[]', '[]' FROM public.market_offers;
CREATE TABLE public.market_brief_requirements (
    brief_id text NOT NULL REFERENCES public.market_briefs(id),
    revision integer NOT NULL CHECK (revision > 0),
    requirements jsonb NOT NULL CHECK (jsonb_typeof(requirements) = 'object'),
    PRIMARY KEY (brief_id,revision)
);
GRANT SELECT, INSERT ON public.market_offer_terms, public.market_brief_requirements TO csh_app;
