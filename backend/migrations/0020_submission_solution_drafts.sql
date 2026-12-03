UPDATE question_submissions
SET draft = (
    SELECT jsonb_agg(
        jsonb_build_object(
            'question', entry.item || '{"answer": ""}'::jsonb,
            'solutions', CASE
                WHEN COALESCE(btrim(entry.item->>'answer'), '') = '' THEN '[]'::jsonb
                ELSE jsonb_build_array(jsonb_build_object(
                    'title', '默认解答',
                    'body', entry.item->>'answer',
                    'make_default', true
                ))
            END
        ) ORDER BY entry.position
    )
    FROM jsonb_array_elements(question_submissions.draft) WITH ORDINALITY AS entry(item, position)
)
WHERE status = 'review';
