-- Keep imported data on the FORCE RLS work order itself. Legacy orders have
-- no review revision and cannot satisfy the live dispatch predicate.
ALTER TABLE work_orders
  ADD COLUMN linear_draft jsonb,
  ADD COLUMN revision uuid,
  ADD COLUMN imported_by text,
  ADD COLUMN approved_revision uuid,
  ADD COLUMN approved_by text,
  ADD COLUMN approved_at timestamptz,
  ADD CONSTRAINT linear_review_binding CHECK (
    (linear_draft IS NULL AND revision IS NULL AND imported_by IS NULL AND approved_revision IS NULL)
    OR (linear_draft IS NOT NULL AND revision IS NOT NULL AND imported_by IS NOT NULL
        AND (approved_revision IS NULL OR
             (approved_revision = revision AND approved_by IS NOT NULL AND approved_at IS NOT NULL
              AND approved_by <> imported_by AND approved_by = linear_draft->>'required_reviewer'
              AND linear_draft->'blockers' = '[]'::jsonb)))
  );

CREATE UNIQUE INDEX work_orders_linear_source ON work_orders
  (org_id, project_id, (linear_draft #>> '{linear_issue,id}'))
  WHERE linear_draft IS NOT NULL;
