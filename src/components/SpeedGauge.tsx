import type { CSSProperties } from "react";
import { LIMIT_STEPS, limitIndex, limitLabel } from "../lib/limits";

interface SpeedGaugeProps {
  limit: number;
  onChange: (limit: number) => void;
}

export function SpeedGauge({ limit, onChange }: SpeedGaugeProps) {
  const index = limitIndex(limit);
  const maxIndex = LIMIT_STEPS.length - 1;
  const fraction = index / maxIndex;
  const angle = -90 + fraction * 180;
  const label = limitLabel(LIMIT_STEPS[index]);

  return (
    <div className="gauge">
      <svg className="gauge-dial" viewBox="0 0 44 28" aria-hidden="true">
        <defs>
          <linearGradient id="gauge-arc" x1="0" x2="1" y1="0" y2="0">
            <stop offset="0" stopColor="var(--green)" />
            <stop offset="0.5" stopColor="var(--yellow)" />
            <stop offset="1" stopColor="var(--red)" />
          </linearGradient>
        </defs>
        <path d="M5 24 A17 17 0 0 1 39 24" fill="none" stroke="url(#gauge-arc)" strokeWidth="4" strokeLinecap="round" />
        <g className="gauge-needle" style={{ transform: `rotate(${angle}deg)` }}>
          <line x1="22" y1="24" x2="22" y2="11" />
        </g>
        <circle cx="22" cy="24" r="2.6" className="gauge-hub" />
      </svg>
      <div className="gauge-text">
        <span className="gauge-caption">Limit</span>
        <span className="gauge-value">{label}</span>
      </div>
      <input
        type="range"
        className="gauge-slider"
        min={0}
        max={maxIndex}
        step={1}
        value={index}
        aria-label="Download speed limit"
        aria-valuetext={label}
        style={{ "--fill": `${fraction * 100}%` } as CSSProperties}
        onChange={(event) => onChange(LIMIT_STEPS[Number(event.target.value)])}
      />
    </div>
  );
}
