ALTER TABLE public.market_briefs ADD COLUMN target_budget_micro_ccd bigint
    CHECK (target_budget_micro_ccd BETWEEN 1 AND budget_micro_ccd);

-- Agreement closes a proposal in the revision immediately following the accepted quote.
-- Existing agreements participate without rewriting their immutable versions or receipts.
CREATE VIEW public.market_agreed_costs AS
    SELECT p.brief_id, SUM(q.price_micro_ccd) AS cost
    FROM public.market_proposals p
    JOIN public.market_quotes q ON q.proposal_id = p.id AND q.revision = p.revision - 1
    WHERE p.status = 'agreed'
    GROUP BY p.brief_id;

GRANT SELECT ON public.market_agreed_costs TO csh_app;
GRANT UPDATE (target_budget_micro_ccd) ON public.market_briefs TO csh_app;
