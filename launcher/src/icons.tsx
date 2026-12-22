import type { ReactNode } from "react";

function Svg({ size = 18, width = 2.2, children, style }: { size?: number; width?: number; children: ReactNode; style?: React.CSSProperties }) {
  return (
    <svg width={size} height={size} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth={width} strokeLinecap="round" strokeLinejoin="round" aria-hidden="true" style={style}>
      {children}
    </svg>
  );
}

export const ServersIcon = () => <Svg size={16}><rect width="20" height="8" x="2" y="2" rx="2" /><rect width="20" height="8" x="2" y="14" rx="2" /><path d="M6 6h.01M6 18h.01" /></Svg>;
export const SettingsIcon = () => <Svg size={16}><path d="M21 4h-7M10 4H3M21 12h-9M8 12H3M21 20h-5M12 20H3M14 2v4M8 10v4M16 18v4" /></Svg>;
export const MinimizeIcon = () => <Svg size={14} width={3}><path d="M5 12h14" /></Svg>;
export const CloseIcon = () => <Svg size={14} width={3}><path d="M6 6l12 12M18 6L6 18" /></Svg>;
export const SearchIcon = () => <Svg><circle cx="11" cy="11" r="8" /><path d="m21 21-4.3-4.3" /></Svg>;
export const RefreshIcon = () => <Svg><path d="M3 12a9 9 0 0 1 9-9 9.75 9.75 0 0 1 6.74 2.74L21 8" /><path d="M21 3v5h-5" /><path d="M21 12a9 9 0 0 1-9 9 9.75 9.75 0 0 1-6.74-2.74L3 16" /><path d="M8 16H3v5" /></Svg>;
export const AlertIcon = () => <Svg size={16} width={2.8}><path d="M12 6.5v7M12 17.5v.01" /></Svg>;
export const CheckIcon = () => <Svg size={16} width={2.8}><path d="m5.5 12.5 4 4 9-9" /></Svg>;
export const InfoIcon = () => <Svg size={15} width={2.4}><circle cx="12" cy="12" r="9.5" /><path d="M12 11v6M12 7.5v.5" /></Svg>;
export const JoinIcon = () => <Svg><path d="M15 3h4a2 2 0 0 1 2 2v14a2 2 0 0 1-2 2h-4" /><path d="m10 17 5-5-5-5" /><path d="M15 12H3" /></Svg>;
export const GlobeIcon = () => <Svg size={14} width={2}><circle cx="12" cy="12" r="10" /><path d="M2 12h20M12 2a15.3 15.3 0 0 1 4 10 15.3 15.3 0 0 1-4 10 15.3 15.3 0 0 1-4-10 15.3 15.3 0 0 1 4-10Z" /></Svg>;
export const KeyIcon = () => <Svg size={14} width={2}><circle cx="7.5" cy="15.5" r="5.5" /><path d="m21 2-9.6 9.6M15.5 7.5l3 3L22 7l-3-3" /></Svg>;
export const LockIcon = () => <Svg size={16} style={{ flex: "none" }}><rect width="18" height="11" x="3" y="11" rx="2" /><path d="M7 11V7a5 5 0 0 1 10 0v4" /></Svg>;
export const NotesIcon = () => <Svg><path d="M2 3h6a4 4 0 0 1 4 4v14a3 3 0 0 0-3-3H2z" /><path d="M22 3h-6a4 4 0 0 0-4 4v14a3 3 0 0 1 3-3h7z" /></Svg>;
export const DownloadIcon = () => <Svg><path d="M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4" /><path d="m7 10 5 5 5-5" /><path d="M12 15V3" /></Svg>;
export const FolderIcon = () => <Svg><path d="M20 20a2 2 0 0 0 2-2V8a2 2 0 0 0-2-2h-7.9a2 2 0 0 1-1.69-.9L9.6 3.9A2 2 0 0 0 7.93 3H4a2 2 0 0 0-2 2v13a2 2 0 0 0 2 2Z" /></Svg>;
export const FlagIcon = ({ language }: { language: string }) => (
  <svg width="30" height="20" viewBox="0 0 30 20" aria-hidden="true" style={{ flex: "none", borderRadius: 3, boxShadow: "0 0 0 1px rgba(16,38,74,.15)" }}>
    {language === "es" ? (
      <>
        <rect width="30" height="20" fill="#AA151B" />
        <rect y="5" width="30" height="10" fill="#F1BF00" />
      </>
    ) : language === "de" ? (
      <>
        <rect width="30" height="7" fill="#000" />
        <rect y="6.67" width="30" height="6.67" fill="#DD0000" />
        <rect y="13.33" width="30" height="6.67" fill="#FFCE00" />
      </>
    ) : language === "en" ? (
      <>
        <rect width="30" height="20" fill="#012169" />
        <path d="M0 0L30 20M30 0L0 20" stroke="#fff" strokeWidth="4" />
        <path d="M0 0L30 20M30 0L0 20" stroke="#C8102E" strokeWidth="1.6" />
        <path d="M15 0v20M0 10h30" stroke="#fff" strokeWidth="6" />
        <path d="M15 0v20M0 10h30" stroke="#C8102E" strokeWidth="3.4" />
      </>
    ) : (
      <>
        <rect width="30" height="20" fill="#fff" />
        <rect width="10" height="20" fill="#0055A4" />
        <rect x="20" width="10" height="20" fill="#EF4135" />
      </>
    )}
  </svg>
);
export const SortIcon = ({ dir }: { dir: "asc" | "desc" | "none" }) =>
  dir === "none" ? (
    <svg width="10" height="12" viewBox="0 0 24 28" fill="none" stroke="currentColor" strokeWidth="3.5" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true" style={{ opacity: 0.55 }}><path d="M6 10l6-6 6 6M6 18l6 6 6-6" /></svg>
  ) : (
    <svg width="10" height="10" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="3.5" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true"><path d={dir === "asc" ? "M6 9l6 6 6-6" : "M6 15l6-6 6 6"} /></svg>
  );
export const StarIcon = ({ fill }: { fill: string }) => (
  <Svg size={20} style={{ fill }}><path d="M12 2 19 10 12 22 5 10Z" /><path d="M5 10h14M12 2 9.5 10 12 22 14.5 10 12 2" /></Svg>
);
