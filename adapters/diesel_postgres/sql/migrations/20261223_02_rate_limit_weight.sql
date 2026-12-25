-- Weighted rate limit consume for `postgres-only` mode.
--
-- `rate_limit_consume_weighted` is `rate_limit_consume` with a cost per lock,
-- so one call can spend several requests (a JSON-RPC batch). It has a name of
-- its own, so the boot check is unambiguous. `rate_limit_consume` stays: old
-- instances use it during a rollout, and both share `rate_limit_state`.
--
-- Apply after 20261210_01_rate_limit_state.sql, BEFORE the new binary.
-- Requires -v db_role=<application role> (grant below).
-- MUST BE APPLIED AS THE TABLE OWNER. Idempotent.

CREATE OR REPLACE FUNCTION rate_limit_consume_weighted(
    p_keys         TEXT[],
    p_interval_us  BIGINT[],
    p_cost_us      BIGINT[],
    p_tolerance_us BIGINT[],
    p_enforced     BOOLEAN[]
) RETURNS TABLE (
    lock_key       TEXT,
    allowed        BOOLEAN,
    retry_after_us BIGINT,
    remaining      BIGINT,
    reset_us       BIGINT,
    committed      BOOLEAN
) LANGUAGE plpgsql AS $$
DECLARE
    now_ts      TIMESTAMPTZ := clock_timestamp();
    now_us      BIGINT := (extract(epoch FROM now_ts) * 1000000)::bigint;
    n           INT := COALESCE(array_length(p_keys, 1), 0);
    i           INT;
    stored      BIGINT;
    tat         BIGINT;
    new_tat     BIGINT;
    allow_at    BIGINT;
    passed      BOOLEAN;
    all_passed  BOOLEAN := TRUE;
    out_allowed BOOLEAN[] := '{}';
    out_tat     BIGINT[] := '{}';
    out_retry   BIGINT[] := '{}';
    out_rem     BIGINT[] := '{}';
    out_reset   BIGINT[] := '{}';
BEGIN
    IF n = 0 THEN
        RETURN;
    END IF;

    INSERT INTO rate_limit_state (key, tat_us, expires_at)
    SELECT k, 0, now_ts FROM unnest(p_keys) AS k ORDER BY k
    ON CONFLICT (key) DO NOTHING;

    PERFORM 1 FROM rate_limit_state
    WHERE key = ANY(p_keys)
    ORDER BY key
    FOR UPDATE;

    FOR i IN 1..n LOOP
        SELECT s.tat_us INTO stored FROM rate_limit_state s WHERE s.key = p_keys[i];
        tat := GREATEST(COALESCE(stored, 0), now_us);
        new_tat := tat + p_cost_us[i];
        allow_at := new_tat - p_tolerance_us[i];
        passed := now_us >= allow_at;
        IF NOT passed AND p_enforced[i] THEN
            all_passed := FALSE;
        END IF;
        out_allowed := array_append(out_allowed, passed);
        out_tat := array_append(out_tat, CASE WHEN passed THEN new_tat ELSE tat END);
        out_retry := array_append(out_retry, CASE WHEN passed THEN 0 ELSE allow_at - now_us END);
        out_rem := array_append(out_rem, CASE WHEN passed
            THEN ((p_tolerance_us[i] - (new_tat - now_us)) / p_interval_us[i])
            ELSE 0 END);
        out_reset := array_append(out_reset, CASE WHEN passed THEN new_tat - now_us ELSE tat - now_us END);
    END LOOP;

    IF all_passed THEN
        FOR i IN 1..n LOOP
            IF out_allowed[i] THEN
                UPDATE rate_limit_state
                SET tat_us = out_tat[i],
                    expires_at = now_ts + out_reset[i] * INTERVAL '1 microsecond'
                WHERE key = p_keys[i];
            END IF;
        END LOOP;
    END IF;

    FOR i IN 1..n LOOP
        lock_key := p_keys[i];
        allowed := out_allowed[i];
        retry_after_us := out_retry[i];
        remaining := out_rem[i];
        reset_us := out_reset[i];
        committed := all_passed;
        RETURN NEXT;
    END LOOP;
END;
$$;

GRANT EXECUTE ON FUNCTION
    rate_limit_consume_weighted(TEXT[], BIGINT[], BIGINT[], BIGINT[], BOOLEAN[])
    TO :"db_role";
