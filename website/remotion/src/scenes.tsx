import React from 'react';
import { AbsoluteFill, interpolate, useCurrentFrame } from 'remotion';
import { DURATION, theme as t } from './theme';

const font = 'ui-sans-serif, system-ui, sans-serif';

export function loopOpacity(frame: number) {
  const fadeIn = interpolate(frame, [0, 8], [0, 1], { extrapolateRight: 'clamp' });
  const fadeOut = interpolate(frame, [DURATION - 12, DURATION - 1], [1, 0], {
    extrapolateLeft: 'clamp',
    extrapolateRight: 'clamp',
  });
  return Math.min(fadeIn, fadeOut);
}

function Stage({ children }: { children: React.ReactNode }) {
  const frame = useCurrentFrame();
  return (
    <AbsoluteFill style={{ background: t.canvas, fontFamily: font }}>
      <AbsoluteFill style={{ opacity: loopOpacity(frame), padding: 48 }}>{children}</AbsoluteFill>
    </AbsoluteFill>
  );
}

function Panel({ children }: { children: React.ReactNode }) {
  return (
    <div
      style={{
        height: '100%',
        borderRadius: 28,
        background: t.card,
        border: `1px solid ${t.border}`,
        padding: 36,
        display: 'flex',
        flexDirection: 'column',
        justifyContent: 'center',
        gap: 18,
      }}
    >
      {children}
    </div>
  );
}

export function DownloadScene() {
  const frame = useCurrentFrame();
  const progress = interpolate(frame, [12, 70], [0, 1], {
    extrapolateLeft: 'clamp',
    extrapolateRight: 'clamp',
  });
  const check = interpolate(frame, [68, 82], [0, 1], {
    extrapolateLeft: 'clamp',
    extrapolateRight: 'clamp',
  });
  return (
    <Stage>
      <Panel>
        <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center' }}>
          <div style={{ color: t.text, fontSize: 28, fontWeight: 650 }}>Coppice</div>
          <div
            style={{
              width: 36,
              height: 36,
              borderRadius: 18,
              background: t.mossDeep,
              color: t.white,
              display: 'grid',
              placeItems: 'center',
              fontSize: 22,
              opacity: check,
              transform: `scale(${0.6 + check * 0.4})`,
            }}
          >
            ✓
          </div>
        </div>
        <div style={{ height: 14, borderRadius: 7, background: t.border, overflow: 'hidden' }}>
          <div style={{ width: `${progress * 100}%`, height: '100%', background: t.moss }} />
        </div>
        <div style={{ color: t.muted, fontSize: 20 }}>
          {progress > 0.98 ? 'Installed' : 'Installing…'}
        </div>
      </Panel>
    </Stage>
  );
}

export function AgentsScene() {
  const frame = useCurrentFrame();
  const claude = interpolate(frame, [18, 36], [0, 1], {
    extrapolateLeft: 'clamp',
    extrapolateRight: 'clamp',
  });
  const codex = interpolate(frame, [42, 60], [0, 1], {
    extrapolateLeft: 'clamp',
    extrapolateRight: 'clamp',
  });
  const row = (label: string, on: number) => (
    <div
      style={{
        display: 'flex',
        alignItems: 'center',
        justifyContent: 'space-between',
        padding: '16px 18px',
        borderRadius: 14,
        background: on > 0.5 ? t.mossSoft : t.field,
        border: `1px solid ${on > 0.5 ? t.mossDeep : t.border}`,
        color: t.text,
        fontSize: 24,
        fontWeight: 600,
      }}
    >
      <span>{label}</span>
      <span style={{ color: t.moss, opacity: on }}>{on > 0.4 ? '✓' : ''}</span>
    </div>
  );
  return (
    <Stage>
      <Panel>
        <div style={{ color: t.muted, fontSize: 18 }}>Repository</div>
        <div style={{ color: t.text, fontSize: 32, fontWeight: 650, marginTop: -8 }}>acme-web</div>
        {row('Claude Code', claude)}
        {row('Codex', codex)}
      </Panel>
    </Stage>
  );
}

export function TicketScene() {
  const frame = useCurrentFrame();
  const pick = interpolate(frame, [24, 48], [0, 1], {
    extrapolateLeft: 'clamp',
    extrapolateRight: 'clamp',
  });
  const press = interpolate(frame, [72, 82, 94], [0, 1, 0], {
    extrapolateLeft: 'clamp',
    extrapolateRight: 'clamp',
  });
  const option = (index: number, selected: boolean) => (
    <div
      style={{
        flex: 1,
        height: 92,
        borderRadius: 12,
        background: selected ? t.mossSoft : t.field,
        border: `2px solid ${selected ? t.moss : t.border}`,
        transform: selected ? 'translateY(-4px)' : 'none',
        opacity: index === 1 ? 0.45 + pick * 0.55 : 1,
      }}
    />
  );
  return (
    <Stage>
      <Panel>
        <div style={{ color: t.text, fontSize: 28, fontWeight: 650 }}>Dark mode toggle</div>
        <div style={{ display: 'flex', gap: 12 }}>
          {option(0, false)}
          {option(1, pick > 0.6)}
          {option(2, false)}
        </div>
        <div style={{ color: t.muted, fontSize: 18 }}>Plan · switch on the Settings row</div>
        <div style={{ display: 'flex', justifyContent: 'flex-end' }}>
          <div
            style={{
              background: t.mossDeep,
              color: t.white,
              borderRadius: 999,
              padding: '12px 22px',
              fontSize: 20,
              fontWeight: 650,
              transform: `scale(${1 - press * 0.06})`,
            }}
          >
            Approve
          </div>
        </div>
      </Panel>
    </Stage>
  );
}

export function DiffScene() {
  const frame = useCurrentFrame();
  const comment = interpolate(frame, [16, 40], [0, 1], {
    extrapolateLeft: 'clamp',
    extrapolateRight: 'clamp',
  });
  const sent = interpolate(frame, [52, 70], [0, 1], {
    extrapolateLeft: 'clamp',
    extrapolateRight: 'clamp',
  });
  const press = interpolate(frame, [84, 94, 108], [0, 1, 0], {
    extrapolateLeft: 'clamp',
    extrapolateRight: 'clamp',
  });
  return (
    <Stage>
      <Panel>
        <div style={{ color: t.muted, fontSize: 18 }}>theme.tsx</div>
        <div style={{ height: 22, borderRadius: 6, background: t.field }} />
        <div
          style={{
            height: 28,
            borderRadius: 6,
            background: t.mossSoft,
            color: t.text,
            fontSize: 18,
            display: 'flex',
            alignItems: 'center',
            paddingLeft: 12,
          }}
        >
          + switch on the Settings row
        </div>
        <div
          style={{
            opacity: comment,
            transform: `translateY(${(1 - comment) * 8}px)`,
            background: t.raised,
            border: `1px solid ${t.borderStrong}`,
            borderRadius: 12,
            padding: '12px 14px',
            color: t.text,
            fontSize: 18,
            display: 'flex',
            justifyContent: 'space-between',
          }}
        >
          <span>Keep the label with the switch</span>
          <span style={{ color: t.moss, opacity: sent }}>{sent > 0.5 ? 'Sent' : ''}</span>
        </div>
        <div style={{ display: 'flex', justifyContent: 'flex-end' }}>
          <div
            style={{
              background: t.mossDeep,
              color: t.white,
              borderRadius: 999,
              padding: '12px 22px',
              fontSize: 20,
              fontWeight: 650,
              transform: `scale(${1 - press * 0.06})`,
            }}
          >
            Merge
          </div>
        </div>
      </Panel>
    </Stage>
  );
}
