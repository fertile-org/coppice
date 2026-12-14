import React from 'react';
import { AbsoluteFill, interpolate, useCurrentFrame } from 'remotion';
import { ClaudeMark, CodexMark, CursorMark } from './logos';
import { DIFF_DURATION, DURATION, STEP_DURATION, theme as t } from './theme';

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

function sceneFade(frame: number, duration: number) {
  const fadeIn = interpolate(frame, [0, 8], [0, 1], { extrapolateRight: 'clamp' });
  const fadeOut = interpolate(frame, [duration - 12, duration - 1], [1, 0], {
    extrapolateLeft: 'clamp',
    extrapolateRight: 'clamp',
  });
  return Math.min(fadeIn, fadeOut);
}

function unit(frame: number, from: number, to: number) {
  return interpolate(frame, [from, to], [0, 1], {
    extrapolateLeft: 'clamp',
    extrapolateRight: 'clamp',
  });
}

function Pointer({ x, y, pressing }: { x: number; y: number; pressing: number }) {
  return (
    <svg
      width="28"
      height="28"
      viewBox="0 0 24 24"
      style={{
        position: 'absolute',
        left: x,
        top: y,
        transform: `scale(${1 - pressing * 0.12})`,
        filter: 'drop-shadow(0 2px 2px rgba(0,0,0,0.55))',
        zIndex: 5,
      }}
    >
      <path
        d="M4 2 L4 18 L8.5 14.2 L12.2 21 L15 19.6 L11.2 12.8 L18 12.2 Z"
        fill={t.white}
        stroke="#18181b"
        strokeWidth="1.4"
      />
    </svg>
  );
}

const SHOWN_AGENTS = ['Claude Code', 'Codex', 'Cursor'] as const;
const AGENT_ON_AT = [28, 62];

export function AgentsScene() {
  const frame = useCurrentFrame();
  const ons = AGENT_ON_AT.map((at) => unit(frame, at, at + 14));
  const press = AGENT_ON_AT.reduce((max, at) => {
    const hit = interpolate(frame, [at + 6, at + 12, at + 18], [0, 1, 0], {
      extrapolateLeft: 'clamp',
      extrapolateRight: 'clamp',
    });
    return Math.max(max, hit);
  }, 0);
  const focus = frame < 56 ? 0 : 1;
  const cards = [
    { label: SHOWN_AGENTS[0], on: ons[0] ?? 0, mark: <ClaudeMark /> },
    { label: SHOWN_AGENTS[1], on: ons[1] ?? 0, mark: <CodexMark /> },
    { label: SHOWN_AGENTS[2], on: 0, mark: <CursorMark /> },
    { label: '+6 more', on: 0, mark: null },
  ];

  return (
    <AbsoluteFill style={{ background: t.canvas, fontFamily: font, opacity: sceneFade(frame, STEP_DURATION) }}>
      <div
        style={{
          position: 'absolute',
          left: 40,
          right: 40,
          top: 32,
          bottom: 32,
          borderRadius: 24,
          background: t.card,
          border: `1px solid ${t.border}`,
          padding: '36px 40px 32px',
          display: 'flex',
          flexDirection: 'column',
          gap: 28,
        }}
      >
        <div>
          <div style={{ color: t.muted, fontSize: 22 }}>Repository</div>
          <div style={{ color: t.text, fontSize: 44, fontWeight: 700, letterSpacing: '-0.03em', marginTop: 4 }}>
            awesome-app
          </div>
        </div>
        <div
          style={{
            flex: 1,
            display: 'grid',
            gridTemplateColumns: '1fr 1fr',
            gridTemplateRows: '1fr 1fr',
            gap: 22,
          }}
        >
          {cards.map((card) => {
            const on = card.on;
            const more = card.label.startsWith('+');
            return (
              <div
                key={card.label}
                style={{
                  display: 'flex',
                  alignItems: 'center',
                  justifyContent: 'space-between',
                  padding: '0 28px',
                  borderRadius: 18,
                  background: on > 0.5 ? t.mossSoft : t.field,
                  border: `2px solid ${on > 0.5 ? t.moss : t.border}`,
                  color: more ? t.muted : t.text,
                  fontSize: 34,
                  fontWeight: 650,
                  gap: 14,
                }}
              >
                <span style={{ display: 'flex', alignItems: 'center', gap: 14, minWidth: 0 }}>
                  {card.mark}
                  <span>{card.label}</span>
                </span>
                <span style={{ color: t.moss, opacity: on, fontSize: 34, flex: 'none' }}>{on > 0.45 ? '✓' : ''}</span>
              </div>
            );
          })}
        </div>
        <Pointer
          x={interpolate(frame, [20, 50, 70, 96], [180, 180, 500, 680], {
            extrapolateLeft: 'clamp',
            extrapolateRight: 'clamp',
          })}
          y={210}
          pressing={press}
        />
      </div>
    </AbsoluteFill>
  );
}

const PLAN_STEPS = ['Add the Settings switch', 'Add a settings test'];

function MiniToggle({ on }: { on: boolean }) {
  return (
    <div
      style={{
        width: 64,
        height: 36,
        borderRadius: 18,
        background: on ? t.mossDeep : '#3f3f46',
        position: 'relative',
        flex: 'none',
      }}
    >
      <div
        style={{
          position: 'absolute',
          top: 3,
          left: on ? 30 : 3,
          width: 30,
          height: 30,
          borderRadius: 15,
          background: t.white,
        }}
      />
    </div>
  );
}

function SettingsChrome({
  selected,
  badge,
  children,
}: {
  selected: boolean;
  badge: boolean;
  children: React.ReactNode;
}) {
  return (
    <div
      style={{
        flex: 1,
        minWidth: 0,
        borderRadius: 16,
        background: t.canvas,
        border: `3px solid ${selected ? t.moss : t.border}`,
        boxShadow: selected ? '0 0 0 4px rgba(107, 155, 122, 0.35)' : 'none',
        padding: '18px 18px 20px',
        display: 'flex',
        flexDirection: 'column',
        gap: 14,
      }}
    >
      <div style={{ display: 'flex', flexDirection: 'column', alignItems: 'flex-start', gap: 8 }}>
        <span style={{ color: t.text, fontSize: 26, fontWeight: 700 }}>Settings</span>
        {badge ? (
          <span
            style={{
              background: t.mossDeep,
              color: t.white,
              borderRadius: 999,
              padding: '4px 10px',
              fontSize: 16,
              fontWeight: 700,
            }}
          >
            Recommended
          </span>
        ) : null}
      </div>
      {children}
    </div>
  );
}

function SettingLine({ label, children }: { label: string; children: React.ReactNode }) {
  return (
    <div
      style={{
        display: 'flex',
        alignItems: 'center',
        justifyContent: 'space-between',
        gap: 8,
        background: t.raised,
        borderRadius: 10,
        padding: '12px 14px',
        color: t.text,
        fontSize: 22,
        fontWeight: 600,
      }}
    >
      <span style={{ whiteSpace: 'nowrap' }}>{label}</span>
      {children}
    </div>
  );
}

export function TicketScene() {
  const frame = useCurrentFrame();
  const steps = [unit(frame, 10, 22), unit(frame, 26, 38)];
  const hoverA = unit(frame, 48, 62);
  const pick = unit(frame, 66, 80);
  const selected = pick > 0.5;
  const toApprove = unit(frame, 92, 110);
  const press = interpolate(frame, [112, 118, 126], [0, 1, 0], {
    extrapolateLeft: 'clamp',
    extrapolateRight: 'clamp',
  });
  const approved = unit(frame, 122, 136);
  const pointerX = interpolate(frame, [48, 66, 92, 112], [220, 120, 120, 600], {
    extrapolateLeft: 'clamp',
    extrapolateRight: 'clamp',
  });
  const pointerY = interpolate(frame, [48, 66, 92, 112], [430, 430, 430, 52], {
    extrapolateLeft: 'clamp',
    extrapolateRight: 'clamp',
  });

  return (
    <AbsoluteFill style={{ background: t.canvas, fontFamily: font, opacity: sceneFade(frame, STEP_DURATION) }}>
      <div
        style={{
          position: 'absolute',
          left: 36,
          right: 36,
          top: 28,
          bottom: 28,
          borderRadius: 24,
          background: t.card,
          border: `1px solid ${t.border}`,
          padding: '32px 36px 28px',
          display: 'flex',
          flexDirection: 'column',
          gap: 28,
        }}
      >
        <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between' }}>
          <div style={{ color: t.text, fontSize: 40, fontWeight: 700, letterSpacing: '-0.03em' }}>
            Dark mode toggle
          </div>
          <div
            style={{
              background: approved > 0.5 ? t.moss : t.mossDeep,
              color: t.white,
              borderRadius: 999,
              padding: '12px 24px',
              fontSize: 26,
              fontWeight: 700,
              transform: `scale(${1 - press * 0.06 + approved * 0.02})`,
              boxShadow: toApprove > 0.7 || approved > 0.4 ? `0 0 0 4px rgba(107, 155, 122, 0.8)` : 'none',
            }}
          >
            {approved > 0.5 ? 'Approved' : 'Approve'}
          </div>
        </div>
        <div style={{ display: 'flex', flexDirection: 'column', gap: 14 }}>
          {PLAN_STEPS.map((step, index) => (
            <div
              key={step}
              style={{
                display: 'flex',
                alignItems: 'center',
                gap: 12,
                opacity: steps[index],
                transform: `translateY(${(1 - steps[index]) * 8}px)`,
                color: t.text,
                fontSize: 32,
                fontWeight: 600,
              }}
            >
              <span
                style={{
                  width: 32,
                  height: 32,
                  borderRadius: 16,
                  background: approved > 0.5 ? t.mossDeep : t.field,
                  border: `1px solid ${approved > 0.5 ? t.moss : t.borderStrong}`,
                  color: approved > 0.5 ? t.white : t.moss,
                  display: 'grid',
                  placeItems: 'center',
                  fontSize: 18,
                  fontWeight: 700,
                  flex: 'none',
                }}
              >
                {approved > 0.5 ? '✓' : index + 1}
              </span>
              <span>{step}</span>
            </div>
          ))}
        </div>
        <div style={{ display: 'flex', gap: 22, alignItems: 'stretch', opacity: 0.35 + hoverA * 0.65 }}>
          <SettingsChrome selected={selected} badge={selected}>
            <SettingLine label="Dark mode">
              <MiniToggle on />
            </SettingLine>
            <SettingLine label="Language">
              <span style={{ color: t.muted, fontSize: 20 }}>English</span>
            </SettingLine>
          </SettingsChrome>
          <SettingsChrome selected={false} badge={false}>
            <div style={{ color: t.muted, fontSize: 20, fontWeight: 650 }}>Theme</div>
            <div style={{ display: 'flex', gap: 4, background: t.field, borderRadius: 10, padding: 4 }}>
              {['Light', 'Dark', 'System'].map((label) => (
                <div
                  key={label}
                  style={{
                    flex: 1,
                    textAlign: 'center',
                    borderRadius: 8,
                    padding: '10px 0',
                    fontSize: 18,
                    fontWeight: 700,
                    background: label === 'Dark' ? t.mossDeep : 'transparent',
                    color: label === 'Dark' ? t.white : t.muted,
                  }}
                >
                  {label}
                </div>
              ))}
            </div>
            <SettingLine label="Start page">
              <span style={{ color: t.muted, fontSize: 20 }}>Board</span>
            </SettingLine>
          </SettingsChrome>
          <SettingsChrome selected={false} badge={false}>
            <div style={{ display: 'flex', gap: 8, flex: 1 }}>
              <div style={{ flex: 1, minHeight: 120, borderRadius: 10, background: '#faf7f2', padding: 10 }}>
                <div style={{ height: 8, width: '55%', borderRadius: 4, background: '#a8a29e', marginBottom: 6 }} />
                <div style={{ height: 6, borderRadius: 3, background: '#e7e0d6', marginBottom: 4 }} />
                <div style={{ height: 6, width: '80%', borderRadius: 3, background: '#e7e0d6' }} />
              </div>
              <div style={{ flex: 1, minHeight: 120, borderRadius: 10, background: '#292524', padding: 10, border: `2px solid ${t.mossDeep}` }}>
                <div style={{ height: 8, width: '55%', borderRadius: 4, background: '#a8a29e', marginBottom: 6 }} />
                <div style={{ height: 6, borderRadius: 3, background: '#57534e', marginBottom: 4 }} />
                <div style={{ height: 6, width: '80%', borderRadius: 3, background: '#57534e' }} />
              </div>
            </div>
            <div style={{ display: 'flex', justifyContent: 'space-between', color: t.muted, fontSize: 18, fontWeight: 650 }}>
              <span>Light</span>
              <span style={{ color: t.moss }}>Dark</span>
            </div>
          </SettingsChrome>
        </div>
        <Pointer x={pointerX} y={pointerY} pressing={Math.max(pick > 0.2 && pick < 0.95 ? 0.4 : 0, press)} />
      </div>
    </AbsoluteFill>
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
