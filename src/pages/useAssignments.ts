import { useEffect, useRef, useState } from "react";
import { api, type Config, type PairedDevice } from "../api";
import { isK98M } from "../k98m";

type Status = "autosave" | "saving" | "checking" | "applied" | "onFocus" | "pending" | "saveFailed";

export function useAssignments(receiverId: string, device: PairedDevice, onSaved: (config: Config) => void) {
  const [status, setStatus] = useState<Status>("autosave");
  const [error, setError] = useState("");
  const revision = useRef(0);
  const pending = useRef(new Set<number>());
  useEffect(() => () => { revision.current++; }, []);

  function resetFeedback() {
    revision.current++;
    setStatus("autosave");
    setError("");
  }

  async function save(change: () => Promise<Config>, cids: number[], app = "") {
    const id = ++revision.current;
    setStatus("saving");
    setError("");
    let config: Config;
    try {
      config = await change();
    } catch (e) {
      setStatus("saveFailed");
      setError(String(e));
      return false;
    }
    onSaved(config);
    for (const cid of cids) pending.current.add(cid);
    const edited = [...pending.current];
    setStatus("checking");
    // The engine receives changes asynchronously. Recheck without blocking editing.
    async function verify() {
      for (const delay of [300, 800]) {
        await new Promise((resolve) => setTimeout(resolve, delay));
        if (revision.current !== id) return;
        const ok = await api.verifyReporting(receiverId, device.slot, device.wpid, edited).catch(() => false);
        if (revision.current !== id) return;
        if (ok) {
          pending.current.clear();
          const conditional = isK98M(device) && app && cids.some((cid) =>
            config.devices[device.wpid]?.applications?.[app]?.[cid]);
          setStatus(conditional ? "onFocus" : "applied");
          return;
        }
      }
      setStatus("pending");
    }
    void verify();
    return true;
  }
  return { status, error, save, resetFeedback };
}

export type SaveAssignment = ReturnType<typeof useAssignments>["save"];
