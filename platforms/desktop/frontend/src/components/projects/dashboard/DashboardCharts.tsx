import type React from 'react';
import type { TooltipPayloadEntry } from 'recharts';
import { Bar, BarChart, CartesianGrid, ResponsiveContainer, Tooltip, XAxis, YAxis } from 'recharts';
import { formatDashboardPercent } from './formatters';

export interface TrendBarDatum {
  key: string;
  axisLabel: string;
  tooltipLabel: string;
  value: number;
  displayValue: string;
}

export interface StackedTokenDatum {
  key: string;
  axisLabel: string;
  tooltipLabel: string;
  promptTokens: number;
  completionTokens: number;
  promptDisplay: string;
  completionDisplay: string;
  totalDisplay: string;
}

type TooltipValue = number | string | ReadonlyArray<number | string>;
type TooltipEntry = TooltipPayloadEntry<TooltipValue, string | number>;

function BarTooltip({
  active,
  payload,
  seriesLabel,
  color,
}: {
  active?: boolean;
  payload?: ReadonlyArray<TooltipEntry>;
  seriesLabel: string;
  color: string;
}): React.JSX.Element | null {
  if (!active || !payload || payload.length === 0) {
    return null;
  }
  const datum = payload[0]?.payload as TrendBarDatum | undefined;
  if (!datum) {
    return null;
  }

  return (
    <div className="dashboard-chart-tooltip">
      <div className="dashboard-chart-tooltip-label">{datum.tooltipLabel}</div>
      <div className="dashboard-chart-tooltip-row">
        <span className="dashboard-chart-tooltip-dot" style={{ background: color }} />
        <span className="dashboard-chart-tooltip-name">{seriesLabel}</span>
        <strong>{datum.displayValue}</strong>
      </div>
    </div>
  );
}

function StackedTokenTooltip({
  active,
  payload,
  promptLabel,
  completionLabel,
  totalLabel,
}: {
  active?: boolean;
  payload?: ReadonlyArray<TooltipEntry>;
  promptLabel: string;
  completionLabel: string;
  totalLabel: string;
}): React.JSX.Element | null {
  if (!active || !payload || payload.length === 0) {
    return null;
  }
  const datum = payload[0]?.payload as StackedTokenDatum | undefined;
  if (!datum) {
    return null;
  }

  return (
    <div className="dashboard-chart-tooltip">
      <div className="dashboard-chart-tooltip-label">{datum.tooltipLabel}</div>
      <div className="dashboard-chart-tooltip-row">
        <span
          className="dashboard-chart-tooltip-dot"
          style={{ background: 'var(--color-chart-tertiary)' }}
        />
        <span className="dashboard-chart-tooltip-name">{promptLabel}</span>
        <strong>{datum.promptDisplay}</strong>
      </div>
      <div className="dashboard-chart-tooltip-row">
        <span
          className="dashboard-chart-tooltip-dot"
          style={{ background: 'var(--color-chart-quaternary)' }}
        />
        <span className="dashboard-chart-tooltip-name">{completionLabel}</span>
        <strong>{datum.completionDisplay}</strong>
      </div>
      <div className="dashboard-chart-tooltip-row is-total">
        <span className="dashboard-chart-tooltip-spacer" />
        <span className="dashboard-chart-tooltip-name">{totalLabel}</span>
        <strong>{datum.totalDisplay}</strong>
      </div>
    </div>
  );
}

function computeTickInterval(count: number): number {
  if (count <= 10) return 0;
  if (count <= 16) return 1;
  if (count <= 32) return 4;
  return Math.max(1, Math.floor(count / 7));
}

function nonNegativeFinite(value: number): number {
  return Number.isFinite(value) ? Math.max(0, value) : 0;
}

export function TrendBarChart({
  data,
  seriesLabel,
  color,
  yAxisFormatter,
  allowDecimals = false,
  testId,
  height = 200,
}: {
  data: TrendBarDatum[];
  seriesLabel: string;
  color: string;
  yAxisFormatter: (value: number) => string;
  allowDecimals?: boolean;
  testId?: string;
  height?: number;
}): React.JSX.Element {
  const interval = computeTickInterval(data.length);
  const maxVal = data.reduce((acc, item) => Math.max(acc, nonNegativeFinite(item.value)), 0);
  const useDecimals = allowDecimals && maxVal > 0 && maxVal < 1;
  const domainMax = useDecimals ? maxVal * 1.15 : maxVal > 0 ? Math.ceil(maxVal * 1.1) : 1;
  const yTicks = !useDecimals && domainMax === 1 ? [0, 1] : undefined;

  return (
    <div
      className="dashboard-recharts-wrap"
      style={{ height }}
      data-testid={testId}
      role="img"
      aria-label={seriesLabel}
    >
      <ResponsiveContainer width="100%" height={height}>
        <BarChart
          data={data}
          margin={{ top: 8, right: 8, bottom: 0, left: 0 }}
          barCategoryGap={data.length <= 10 ? '32%' : '22%'}
        >
          <CartesianGrid vertical={false} stroke="var(--color-chart-grid)" strokeDasharray="3 4" />
          <XAxis
            dataKey="axisLabel"
            axisLine={false}
            tickLine={false}
            interval={interval}
            tick={{ fill: 'var(--color-text-muted)', fontSize: 11 }}
            dy={6}
          />
          <YAxis
            axisLine={false}
            tickLine={false}
            width={42}
            domain={[0, domainMax]}
            ticks={yTicks}
            tickCount={4}
            allowDecimals={useDecimals}
            tickFormatter={yAxisFormatter}
            tick={{ fill: 'var(--color-text-muted)', fontSize: 11 }}
          />
          <Tooltip
            cursor={{ fill: 'var(--color-chart-track)', radius: 6 }}
            wrapperStyle={{ outline: 'none' }}
            content={(props) => (
              <BarTooltip
                active={props.active}
                payload={props.payload as ReadonlyArray<TooltipEntry> | undefined}
                seriesLabel={seriesLabel}
                color={color}
              />
            )}
          />
          <Bar
            dataKey="value"
            name={seriesLabel}
            fill={color}
            radius={[6, 6, 2, 2]}
            maxBarSize={36}
            isAnimationActive={false}
          />
        </BarChart>
      </ResponsiveContainer>
    </div>
  );
}

export function getStackedSegmentRadii(
  series: 'prompt' | 'completion',
  promptTokens: number,
  completionTokens: number
): [number, number, number, number] {
  const hasPrompt = nonNegativeFinite(promptTokens) > 0;
  const hasCompletion = nonNegativeFinite(completionTokens) > 0;
  if (series === 'prompt') {
    return hasCompletion ? [0, 0, 2, 2] : [6, 6, 2, 2];
  }
  return hasPrompt ? [6, 6, 0, 0] : [6, 6, 2, 2];
}

function roundedRectPath(
  x: number,
  y: number,
  width: number,
  height: number,
  radii: [number, number, number, number]
): string {
  const maxR = Math.min(width / 2, height / 2);
  const [tl, tr, br, bl] = radii.map((r) => Math.max(0, Math.min(r, maxR)));
  return [
    `M${x + tl},${y}`,
    `H${x + width - tr}`,
    tr > 0 ? `Q${x + width},${y} ${x + width},${y + tr}` : `L${x + width},${y}`,
    `V${y + height - br}`,
    br > 0
      ? `Q${x + width},${y + height} ${x + width - br},${y + height}`
      : `L${x + width},${y + height}`,
    `H${x + bl}`,
    bl > 0 ? `Q${x},${y + height} ${x},${y + height - bl}` : `L${x},${y + height}`,
    `V${y + tl}`,
    tl > 0 ? `Q${x},${y} ${x + tl},${y}` : `L${x},${y}`,
    'Z',
  ].join('');
}

export interface StackedBarShapeProps {
  x?: number | null;
  y?: number | null;
  width?: number | null;
  height?: number | null;
  fill?: string;
  payload?: StackedTokenDatum;
}

export function renderStackedSegmentShape(
  series: 'prompt' | 'completion',
  props: StackedBarShapeProps
): React.JSX.Element {
  const { x, y, width, height, fill, payload } = props;
  if (
    typeof x !== 'number' ||
    typeof y !== 'number' ||
    typeof width !== 'number' ||
    typeof height !== 'number' ||
    !Number.isFinite(x) ||
    !Number.isFinite(y) ||
    !Number.isFinite(width) ||
    !Number.isFinite(height) ||
    width <= 0 ||
    height <= 0
  ) {
    return <g />;
  }
  const radii = getStackedSegmentRadii(
    series,
    payload?.promptTokens ?? 0,
    payload?.completionTokens ?? 0
  );
  return (
    <path
      d={roundedRectPath(x, y, width, height, radii)}
      fill={fill}
      data-series={series}
      data-radii={radii.join(',')}
    />
  );
}

export function StackedTokenBarChart({
  data,
  promptLabel,
  completionLabel,
  totalLabel,
  yAxisFormatter,
  testId,
  height = 210,
}: {
  data: StackedTokenDatum[];
  promptLabel: string;
  completionLabel: string;
  totalLabel: string;
  yAxisFormatter: (value: number) => string;
  testId?: string;
  height?: number;
}): React.JSX.Element {
  const interval = computeTickInterval(data.length);
  const maxVal = data.reduce(
    (acc, item) =>
      Math.max(
        acc,
        nonNegativeFinite(item.promptTokens) + nonNegativeFinite(item.completionTokens)
      ),
    0
  );
  const domainMax = maxVal > 0 ? Math.ceil(maxVal * 1.1) : 1;
  const yTicks = domainMax === 1 ? [0, 1] : undefined;

  return (
    <div
      className="dashboard-recharts-wrap"
      style={{ height }}
      data-testid={testId}
      role="img"
      aria-label={totalLabel}
    >
      <ResponsiveContainer width="100%" height={height}>
        <BarChart
          data={data}
          margin={{ top: 8, right: 8, bottom: 0, left: 0 }}
          barCategoryGap={data.length <= 10 ? '32%' : '22%'}
        >
          <CartesianGrid vertical={false} stroke="var(--color-chart-grid)" strokeDasharray="3 4" />
          <XAxis
            dataKey="axisLabel"
            axisLine={false}
            tickLine={false}
            interval={interval}
            tick={{ fill: 'var(--color-text-muted)', fontSize: 11 }}
            dy={6}
          />
          <YAxis
            axisLine={false}
            tickLine={false}
            width={44}
            domain={[0, domainMax]}
            ticks={yTicks}
            tickCount={4}
            allowDecimals={false}
            tickFormatter={yAxisFormatter}
            tick={{ fill: 'var(--color-text-muted)', fontSize: 11 }}
          />
          <Tooltip
            cursor={{ fill: 'var(--color-chart-track)', radius: 6 }}
            wrapperStyle={{ outline: 'none' }}
            content={(props) => (
              <StackedTokenTooltip
                active={props.active}
                payload={props.payload as ReadonlyArray<TooltipEntry> | undefined}
                promptLabel={promptLabel}
                completionLabel={completionLabel}
                totalLabel={totalLabel}
              />
            )}
          />
          <Bar
            dataKey="promptTokens"
            name={promptLabel}
            stackId="tokens"
            fill="var(--color-chart-tertiary)"
            shape={(props: StackedBarShapeProps) => renderStackedSegmentShape('prompt', props)}
            maxBarSize={36}
            isAnimationActive={false}
          />
          <Bar
            dataKey="completionTokens"
            name={completionLabel}
            stackId="tokens"
            fill="var(--color-chart-quaternary)"
            shape={(props: StackedBarShapeProps) => renderStackedSegmentShape('completion', props)}
            maxBarSize={36}
            isAnimationActive={false}
          />
        </BarChart>
      </ResponsiveContainer>
    </div>
  );
}

export interface SegmentedSharePart {
  key: string;
  label: string;
  value: number;
  displayValue: string;
  color: string;
}

export function SegmentedShareBar({
  parts,
  ariaLabel,
  testId,
}: {
  parts: [SegmentedSharePart, SegmentedSharePart];
  ariaLabel: string;
  testId?: string;
}): React.JSX.Element {
  const [first, second] = parts;
  const firstValue = nonNegativeFinite(first.value);
  const secondValue = nonNegativeFinite(second.value);
  const total = firstValue + secondValue;
  const firstRatio = total > 0 ? firstValue / total : 0;
  const secondRatio = total > 0 ? secondValue / total : 0;
  const hasBoth = firstValue > 0 && secondValue > 0;

  return (
    <div className="dashboard-share-block" data-testid={testId}>
      <div className="dashboard-share-track" role="img" aria-label={ariaLabel}>
        {total > 0 && (
          <>
            {firstValue > 0 && (
              <span
                className="dashboard-share-segment"
                style={{
                  width: `${firstRatio * 100}%`,
                  background: first.color,
                  borderRadius: hasBoth ? '999px 2px 2px 999px' : '999px',
                }}
              />
            )}
            {secondValue > 0 && (
              <span
                className="dashboard-share-segment"
                style={{
                  width: `${secondRatio * 100}%`,
                  background: second.color,
                  borderRadius: hasBoth ? '2px 999px 999px 2px' : '999px',
                }}
              />
            )}
          </>
        )}
      </div>
      <div className="dashboard-share-legend">
        {parts.map((part) => {
          const ratio = total > 0 ? nonNegativeFinite(part.value) / total : 0;
          return (
            <div key={part.key} className="dashboard-share-legend-item">
              <span className="dashboard-share-swatch" style={{ background: part.color }} />
              <span className="dashboard-share-label">{part.label}</span>
              <span className="dashboard-share-value">
                <strong>{part.displayValue}</strong>
                {total > 0 && (
                  <span className="dashboard-share-pct">{formatDashboardPercent(ratio, 0)}</span>
                )}
              </span>
            </div>
          );
        })}
      </div>
    </div>
  );
}

export function RankedBarRow({
  leading,
  label,
  meta,
  primaryValue,
  shareLabel,
  ratio,
  barColor,
  isActive = false,
  onClick,
  testId,
}: {
  leading?: React.ReactNode;
  label: React.ReactNode;
  meta?: React.ReactNode;
  primaryValue: string;
  shareLabel?: string;
  ratio: number;
  barColor: string;
  isActive?: boolean;
  onClick?: () => void;
  testId?: string;
}): React.JSX.Element {
  const widthPct = Math.min(100, Math.max(0, Number.isFinite(ratio) ? ratio * 100 : 0));
  const content = (
    <>
      <div className="dashboard-ranked-row-top">
        <div className="dashboard-ranked-row-main">
          {leading && (
            <span className="dashboard-ranked-leading" aria-hidden="true">
              {leading}
            </span>
          )}
          <div className="dashboard-ranked-text">
            <span className="dashboard-ranked-label">{label}</span>
            {meta && <span className="dashboard-ranked-meta">{meta}</span>}
          </div>
        </div>
        <div className="dashboard-ranked-values">
          <span className="dashboard-ranked-value">{primaryValue}</span>
          {shareLabel && <span className="dashboard-ranked-share">{shareLabel}</span>}
        </div>
      </div>
      <div className="dashboard-progress-track" aria-hidden="true">
        <div
          className="dashboard-progress-fill"
          style={{
            width: `${widthPct}%`,
            background: barColor,
          }}
        />
      </div>
    </>
  );

  if (onClick) {
    return (
      <button
        type="button"
        className={`dashboard-ranked-row is-interactive${isActive ? ' is-active' : ''}`}
        aria-pressed={isActive}
        onClick={onClick}
        data-testid={testId}
      >
        {content}
      </button>
    );
  }

  return (
    <div className="dashboard-ranked-row" data-testid={testId}>
      {content}
    </div>
  );
}
