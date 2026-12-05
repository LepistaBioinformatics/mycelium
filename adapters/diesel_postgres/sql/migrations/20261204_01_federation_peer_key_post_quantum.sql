-- Federation peer keys for post-quantum signatures (PQC-SIG-02).
--
-- A peer running with `postQuantumSignatures = "dual"` publishes, next to the
-- Ed25519 key of each version, an ML-DSA-65 key under the same kid. Storing
-- both needs two changes to federation_peer_key:
--
-- public_key: an ML-DSA-65 public key is 1952 bytes, 2603 characters as
-- Base64URL without padding (an Ed25519 one is 43). The column was
-- VARCHAR(64).
--
-- primary key: one row per (peer_id, kid, alg) instead of one per
-- (peer_id, kid), so the two keys of one kid coexist.
--
-- Existing rows are kept as they are: every one is an EdDSA key, so rows
-- unique by (peer_id, kid) stay unique by (peer_id, kid, alg), and widening a
-- VARCHAR rewrites nothing. A gateway of the previous release keeps working
-- on the migrated table, so apply this file before deploying the new one.
-- Without it, the keys of a peer in dual mode cannot be stored and its
-- handshake fails; peers signing with Ed25519 alone are not affected.
--
-- Fresh installs get this from up.sql. MUST BE APPLIED AS THE TABLE OWNER
-- (normally the superuser that ran up.sql). Every statement is idempotent;
-- the primary key is replaced in a single statement, so the table is never
-- left without one.

ALTER TABLE federation_peer_key
    ALTER COLUMN public_key TYPE VARCHAR(2603);

ALTER TABLE federation_peer_key
    DROP CONSTRAINT IF EXISTS federation_peer_key_pkey,
    ADD CONSTRAINT federation_peer_key_pkey PRIMARY KEY (peer_id, kid, alg);
