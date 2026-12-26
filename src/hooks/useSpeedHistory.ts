import { useEffect, useRef, useState } from "react";

const POINTS = 40;
const SAMPLE_MS = 500;

export function useSpeedHistory(current: number): number[] {
  const latest = useRef(current);
  latest.current = current;
  const [history, setHistory] = useState<number[]>(() => Array(POINTS).fill(current));

  useEffect(() => {
    const timer = window.setInterval(() => {
      setHistory((prev) => [...prev.slice(1), latest.current]);
    }, SAMPLE_MS);
    return () => window.clearInterval(timer);
  }, []);

  return history;
}
