import { useEffect, useState } from "react";
import { store } from "../lib/store";
import type { ScanResult } from "../lib/backend";
import { Dialog } from "./Dialog";

export function ScanDialog({ id, onClose }: { id: string; onClose: () => void }) {
  const [result, setResult] = useState<ScanResult | null>(null);
  useEffect(() => {
    let active = true;
    void store.scanDefender(id).then(value => { if (active) setResult(value); })
      .catch(error => { if (active) setResult({ status: "couldNotScan", message: String(error) }); });
    return () => { active = false; };
  }, [id]);
  return <Dialog title="Scan with Defender" onClose={onClose}>
    <div className="dialog-form">
      <p role="status">{!result ? "Scanning…" : result.status === "clean" ? "Clean" : result.status === "threat" ? "Threat" : "Could not scan"}</p>
      {result && <p>{result.message}</p>}
      <div className="dialog-actions"><button className="button" onClick={onClose}>Close</button></div>
    </div>
  </Dialog>;
}
