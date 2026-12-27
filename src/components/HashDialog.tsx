import { useEffect, useState } from "react";
import { store } from "../lib/store";
import { Dialog } from "./Dialog";

export function HashDialog({ id, onClose }: { id: string; onClose: () => void }) {
  const [hash, setHash] = useState("");
  const [expected, setExpected] = useState("");
  const [error, setError] = useState("");
  useEffect(() => {
    let active = true;
    void store.sha256(id).then(value => { if (active) setHash(value); })
      .catch(error => { if (active) setError(String(error)); });
    return () => { active = false; };
  }, [id]);
  const normalized = expected.trim().toLowerCase();
  const valid = /^[a-f0-9]{64}$/.test(normalized);
  return <Dialog title="Verify SHA-256" onClose={onClose}>
    <div className="dialog-form">
      {error ? <p role="alert" className="field-error">{error}</p> :
        hash ? <p className="mono" style={{ overflowWrap: "anywhere" }}>{hash}</p> : <p role="status">Computing SHA-256…</p>}
      <label className="field"><span className="field-label">Expected SHA-256</span>
        <input className="input" value={expected} onChange={e => setExpected(e.target.value)} placeholder="Paste 64 hexadecimal characters" />
      </label>
      {normalized && <p role="status">{!valid ? "Enter a valid SHA-256 hash." : !hash ? "Waiting for hash." : hash === normalized ? "Hashes match." : "Hashes do not match."}</p>}
      <div className="dialog-actions"><button className="button" onClick={onClose}>Close</button></div>
    </div>
  </Dialog>;
}
