import React from 'react';
import { AbsoluteFill, interpolate, useCurrentFrame } from 'remotion';
import { DIFF_DURATION, DURATION, theme as t } from './theme';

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

const COMMENT = 'Keep the label with the switch';
const mono = 'ui-monospace, SFMono-Regular, Menlo, Consolas, monospace';

function clampUnit(frame: number, from: number, to: number) {
  return interpolate(frame, [from, to], [0, 1], {
    extrapolateLeft: 'clamp',
    extrapolateRight: 'clamp',
  });
}

export function DiffScene() {
  const frame = useCurrentFrame();
  const fade = Math.min(
    interpolate(frame, [0, 8], [0, 1], { extrapolateRight: 'clamp' }),
    interpolate(frame, [DIFF_DURATION - 12, DIFF_DURATION - 1], [1, 0], {
      extrapolateLeft: 'clamp',
      extrapolateRight: 'clamp',
    }),
  );
  const hover = clampUnit(frame, 10, 26);
  const click = interpolate(frame, [28, 32, 36], [0, 1, 0], {
    extrapolateLeft: 'clamp',
    extrapolateRight: 'clamp',
  });
  const composer = clampUnit(frame, 34, 46);
  const typed = Math.round(
    interpolate(frame, [48, 108], [0, COMMENT.length], {
      extrapolateLeft: 'clamp',
      extrapolateRight: 'clamp',
    }),
  );
  const toButton = clampUnit(frame, 110, 122);
  const addPress = interpolate(frame, [124, 127, 130], [0, 1, 0], {
    extrapolateLeft: 'clamp',
    extrapolateRight: 'clamp',
  });
  const attached = frame >= 130 ? 1 : 0;
  const acceptGlow = clampUnit(frame, 146, 158);
  const mergeGlow = clampUnit(frame, 164, 174);
  const draft = COMMENT.slice(0, typed);
  const showComposer = composer > 0.02 && attached === 0;
  const showBubble = attached === 1;

  const rowH = 52;
  const headerH = 64;
  const lineTop = (index: number) => headerH + index * rowH;
  const targetMidY = lineTop(2) + rowH / 2;
  const composerTop = lineTop(3);
  const buttonX = 168;
  const buttonY = composerTop + 108;
  const cursorX = interpolate(frame, [0, 26, 36, 122, 130, 150], [640, 210, 250, buttonX + 28, buttonX + 28, 742], {
    extrapolateLeft: 'clamp',
    extrapolateRight: 'clamp',
  });
  const cursorY = interpolate(frame, [0, 26, 36, 122, 130, 150], [48, targetMidY, targetMidY + 8, buttonY + 8, buttonY + 8, 532], {
    extrapolateLeft: 'clamp',
    extrapolateRight: 'clamp',
  });
  const pointerX = cursorX;
  const pointerY = cursorY;
  const pressing = Math.max(click, addPress);

  const line = (
    index: number,
    oldNo: string,
    newNo: string,
    sign: '' | '-' | '+',
    code: string,
    hot: boolean,
  ) => {
    const insert = sign === '+';
    const remove = sign === '-';
    const hotMix = hot ? hover * (1 - attached * 0.35) : 0;
    const background = remove ? t.dangerSoft : insert ? t.successSoft : 'transparent';
    return (
      <div
        key={code}
        style={{
          position: 'absolute',
          left: 0,
          right: 0,
          top: lineTop(index) + (index === 3 ? (attached ? 96 : 156 * composer) : 0),
          height: rowH,
          display: 'flex',
          alignItems: 'center',
          background,
          boxShadow: hotMix > 0.2 ? `inset 0 0 0 2px ${t.moss}` : 'none',
          color: t.text,
          fontFamily: mono,
          fontSize: 26,
          letterSpacing: '-0.02em',
        }}
      >
        <span style={{ width: 64, textAlign: 'right', color: t.mutedDim, fontSize: 22 }}>{oldNo}</span>
        <span style={{ width: 64, textAlign: 'right', color: t.mutedDim, fontSize: 22 }}>{newNo}</span>
        <span
          style={{
            width: 36,
            textAlign: 'center',
            color: remove ? t.danger : insert ? t.moss : 'transparent',
            fontWeight: 700,
          }}
        >
          {sign || ' '}
        </span>
        <span style={{ whiteSpace: 'pre' }}>{code}</span>
      </div>
    );
  };

  return (
    <AbsoluteFill style={{ background: t.canvas, fontFamily: font, opacity: fade }}>
      <div
        style={{
          position: 'absolute',
          left: 20,
          right: 20,
          top: 16,
          bottom: 16,
          borderRadius: 18,
          background: t.card,
          border: `1px solid ${t.border}`,
          overflow: 'hidden',
        }}
      >
        <div
          style={{
            height: headerH,
            display: 'flex',
            alignItems: 'center',
            gap: 12,
            padding: '0 22px',
            borderBottom: `1px solid ${t.border}`,
            background: t.raised,
          }}
        >
          <span style={{ color: t.mutedDim, fontFamily: mono, fontSize: 22 }}>src/</span>
          <span style={{ color: t.text, fontFamily: mono, fontSize: 26, fontWeight: 650, marginLeft: -8 }}>
            ThemeToggle.tsx
          </span>
          <span style={{ marginLeft: 'auto', fontFamily: mono, fontSize: 22 }}>
            <span style={{ color: t.moss }}>+1</span>
            <span style={{ color: t.danger, marginLeft: 10 }}>−1</span>
          </span>
        </div>

        {line(0, '12', '12', '', 'return (', false)}
        {line(1, '13', '', '-', '<button>Theme</button>', false)}
        {line(2, '', '13', '+', '<label>Dark mode <Switch /></label>', true)}
        {line(3, '14', '14', '', ');', false)}

        {showComposer && (
          <div
            style={{
              position: 'absolute',
              left: 148,
              right: 22,
              top: composerTop + (1 - composer) * 10,
              opacity: composer * (1 - attached),
              background: t.canvas,
              border: `1px solid ${t.borderStrong}`,
              borderRadius: 12,
              padding: '14px 16px 12px',
              boxShadow: '0 10px 28px rgba(0,0,0,0.45)',
            }}
          >
            <div
              style={{
                minHeight: 58,
                borderRadius: 8,
                background: t.field,
                border: `1px solid ${t.borderStrong}`,
                color: t.text,
                fontSize: 24,
                lineHeight: '34px',
                padding: '10px 12px',
                fontFamily: font,
              }}
            >
              {draft || <span style={{ color: t.mutedDim }}>Leave a comment…</span>}
              {typed < COMMENT.length && (
                <span
                  style={{
                    display: 'inline-block',
                    width: 2,
                    height: 26,
                    marginLeft: 2,
                    background: t.text,
                    transform: 'translateY(4px)',
                    opacity: Math.floor(frame / 8) % 2 === 0 ? 1 : 0,
                  }}
                />
              )}
            </div>
            <div style={{ display: 'flex', gap: 10, marginTop: 12 }}>
              <div
                style={{
                  background: draft ? t.mossDeep : t.border,
                  color: draft ? t.white : t.mutedDim,
                  borderRadius: 8,
                  padding: '8px 16px',
                  fontSize: 20,
                  fontWeight: 650,
                  transform: `scale(${1 - addPress * 0.06})`,
                  boxShadow: toButton > 0.8 ? `0 0 0 3px ${t.moss}` : 'none',
                }}
              >
                Add comment
              </div>
              <div style={{ color: t.muted, fontSize: 20, padding: '8px 8px' }}>Cancel</div>
            </div>
          </div>
        )}

        {showBubble && (
          <div
            style={{
              position: 'absolute',
              left: 148,
              right: 22,
              top: composerTop,
              opacity: attached,
              transform: `translateY(${(1 - attached) * 8}px)`,
              background: t.mossSoft,
              border: `1px solid ${t.mossDeep}`,
              borderLeft: `4px solid ${t.moss}`,
              borderRadius: 10,
              padding: '12px 16px',
              color: t.text,
              fontSize: 24,
              lineHeight: 1.35,
            }}
          >
            {COMMENT}
          </div>
        )}

        <div
          style={{
            position: 'absolute',
            left: 0,
            right: 0,
            bottom: 0,
            height: 72,
            display: 'flex',
            alignItems: 'center',
            justifyContent: 'flex-end',
            gap: 12,
            padding: '0 22px',
            borderTop: `1px solid ${t.border}`,
            background: t.raised,
          }}
        >
          <div
            style={{
              background: t.mossDeep,
              color: t.white,
              borderRadius: 8,
              padding: '10px 18px',
              fontSize: 22,
              fontWeight: 650,
              boxShadow: acceptGlow > 0.4 ? `0 0 0 ${3 + acceptGlow * 3}px rgba(107, 155, 122, 0.85)` : 'none',
              transform: `scale(${1 + acceptGlow * 0.04})`,
            }}
          >
            Accept
          </div>
          <div
            style={{
              background: t.border,
              color: t.white,
              borderRadius: 8,
              padding: '10px 18px',
              fontSize: 22,
              fontWeight: 650,
              border: `1px solid ${mergeGlow > 0.4 ? t.moss : t.borderStrong}`,
              boxShadow: mergeGlow > 0.4 ? `0 0 0 ${3 + mergeGlow * 3}px rgba(107, 155, 122, 0.85)` : 'none',
              transform: `scale(${1 + mergeGlow * 0.04})`,
            }}
          >
            Merge
          </div>
        </div>

        <svg
          width="28"
          height="28"
          viewBox="0 0 24 24"
          style={{
            position: 'absolute',
            left: pointerX,
            top: pointerY,
            transform: `scale(${1 - pressing * 0.12})`,
            filter: 'drop-shadow(0 2px 2px rgba(0,0,0,0.55))',
            zIndex: 4,
          }}
        >
          <path d="M4 2 L4 18 L8.5 14.2 L12.2 21 L15 19.6 L11.2 12.8 L18 12.2 Z" fill={t.white} stroke="#18181b" strokeWidth="1.4" />
        </svg>
      </div>
    </AbsoluteFill>
  );
}
