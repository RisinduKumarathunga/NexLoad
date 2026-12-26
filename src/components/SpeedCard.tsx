import { memo } from "react";
import { ArrowDownIcon, ArrowUpIcon } from "../icons/Icons";
import { formatSpeed, splitSpeed } from "../lib/format";

interface SpeedCardProps {
  direction: "download" | "upload";
  speed: number;
  history: number[];
}

const WIDTH = 240;
const HEIGHT = 64;
const PAD = 4;

function graphPoints(history: number[]): string {
  const peak = Math.max(...history);
  const low = Math.min(...history);
  const max = peak > 0 ? peak * 1.1 : 1;
  const min = low > 0 ? low * 0.7 : 0;
  const range = Math.max(max - min, 1);
  const step = (WIDTH - PAD * 2) / Math.max(1, history.length - 1);
  return history
    .map((value, i) => {
      const x = PAD + i * step;
      const y = HEIGHT - PAD - ((value - min) / range) * (HEIGHT - PAD * 2);
      return `${x.toFixed(1)},${y.toFixed(1)}`;
    })
    .join(" ");
}

export const SpeedCard = memo(function SpeedCard({ direction, speed, history }: SpeedCardProps) {
  const isDownload = direction === "download";
  const { value, unit } = splitSpeed(speed);
  const label = isDownload ? "Download speed" : "Upload speed";
  const DirectionIcon = isDownload ? ArrowDownIcon : ArrowUpIcon;

  return (
    <section className={`speed-card speed-${direction}`} aria-label={`${label}: ${formatSpeed(speed)}`}>
      <div className="speed-text">
        <span className="speed-label">
          <DirectionIcon size={16} />
          {label}
        </span>
        <span className="speed-value" aria-hidden="true">
          {value}
          <span className="speed-unit">{unit}</span>
        </span>
      </div>
      <svg
        className="speed-graph"
        viewBox={`0 0 ${WIDTH} ${HEIGHT}`}
        preserveAspectRatio="none"
        aria-hidden="true"
      >
        <polyline points={graphPoints(history)} vectorEffect="non-scaling-stroke" />
      </svg>
    </section>
  );
});
