import type { TurnManeuver } from "../types/models";

interface IconProps {
  className?: string;
  size?: number;
}

export function VolcanoIcon({ className = "", size = 20 }: IconProps) {
  return (
    <svg
      width={size}
      height={size}
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      strokeWidth="2"
      strokeLinecap="square"
      strokeLinejoin="miter"
      aria-hidden="true"
      className={className}
    >
      <path d="M3 20L9 9H15L21 20H3Z" />
      <path d="M9.5 6C10.5 4.2 13.5 4.2 14.5 6" />
      <path d="M12 2V4" />
    </svg>
  );
}

export function ShelterIcon({ className = "", size = 20 }: IconProps) {
  return (
    <svg
      width={size}
      height={size}
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      strokeWidth="2"
      strokeLinecap="square"
      strokeLinejoin="miter"
      aria-hidden="true"
      className={className}
    >
      <path d="M3 11L12 4L21 11" />
      <path d="M5 10V20H19V10" />
      <path d="M12 12V18" />
      <path d="M9 15H15" />
    </svg>
  );
}

export function HazardTriangleIcon({ className = "", size = 20 }: IconProps) {
  return (
    <svg
      width={size}
      height={size}
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      strokeWidth="2"
      strokeLinecap="square"
      strokeLinejoin="miter"
      aria-hidden="true"
      className={className}
    >
      <path d="M12 3L22 20H2L12 3Z" />
      <path d="M12 9V14" />
      <rect x="11" y="16.5" width="2" height="2" fill="currentColor" stroke="none" />
    </svg>
  );
}

export function AshPlumeIcon({ className = "", size = 20 }: IconProps) {
  return (
    <svg
      width={size}
      height={size}
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      strokeWidth="2"
      strokeLinecap="square"
      strokeLinejoin="miter"
      aria-hidden="true"
      className={className}
    >
      <path d="M3 19L8 12L12 16L15 13L21 19" />
      <path d="M7 8C8.5 5.5 13 5 16 6.5C18.5 7.5 20 7.5 21 6.5" />
      <path d="M11 10.5C13.5 9.5 16.5 9.5 19.5 10.5" />
    </svg>
  );
}

export function RouteSafeIcon({ className = "", size = 20 }: IconProps) {
  return (
    <svg
      width={size}
      height={size}
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      strokeWidth="2"
      strokeLinecap="square"
      strokeLinejoin="miter"
      aria-hidden="true"
      className={className}
    >
      <path d="M4 19L11 12L17 12" />
      <path d="M13 8L17 12L13 16" />
      <path d="M20 5V19" />
    </svg>
  );
}

export function TurnArrowIcon({
  maneuver,
  className = "",
  size = 24,
}: IconProps & { maneuver: TurnManeuver }) {
  if (maneuver === "arrive") {
    return <ShelterIcon className={className} size={size} />;
  }

  let path = "M12 20V5M7 10L12 5L17 10";
  if (maneuver === "left") {
    path = "M16 20V11H6M10 7L6 11L10 15";
  } else if (maneuver === "right") {
    path = "M8 20V11H18M14 7L18 11L14 15";
  } else if (maneuver === "slight_left") {
    path = "M14 20V13L7 6M7 11V6H12";
  } else if (maneuver === "slight_right") {
    path = "M10 20V13L17 6M17 11V6H12";
  } else if (maneuver === "sharp_left") {
    path = "M16 20V8L7 17M7 12V17H12";
  } else if (maneuver === "sharp_right") {
    path = "M8 20V8L17 17M17 12V17H12";
  } else if (maneuver === "u_turn") {
    path = "M16 20V9C16 6.2 13.8 4 11 4C8.2 4 6 6.2 6 9V17M3 14L6 17L9 14";
  }

  return (
    <svg
      width={size}
      height={size}
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      strokeWidth="2.4"
      strokeLinecap="square"
      strokeLinejoin="miter"
      aria-hidden="true"
      className={className}
    >
      <path d={path} />
    </svg>
  );
}

export function GpsTargetIcon({ className = "", size = 20 }: IconProps) {
  return (
    <svg
      width={size}
      height={size}
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      strokeWidth="2"
      strokeLinecap="square"
      strokeLinejoin="miter"
      aria-hidden="true"
      className={className}
    >
      <circle cx="12" cy="12" r="6" />
      <path d="M12 2V6M12 18V22M2 12H6M18 12H22" />
      <circle cx="12" cy="12" r="1.5" fill="currentColor" stroke="none" />
    </svg>
  );
}

export function SpeakerIcon({
  muted = false,
  className = "",
  size = 20,
}: IconProps & { muted?: boolean }) {
  return (
    <svg
      width={size}
      height={size}
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      strokeWidth="2"
      strokeLinecap="square"
      strokeLinejoin="miter"
      aria-hidden="true"
      className={className}
    >
      <path d="M4 9H8L13 5V19L8 15H4V9Z" />
      {muted ? (
        <path d="M16 9L21 15M21 9L16 15" />
      ) : (
        <>
          <path d="M16.5 9C17.8 10.6 17.8 13.4 16.5 15" />
          <path d="M19.5 6.5C21.8 9.6 21.8 14.4 19.5 17.5" />
        </>
      )}
    </svg>
  );
}

export function DownloadPackIcon({ className = "", size = 20 }: IconProps) {
  return (
    <svg
      width={size}
      height={size}
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      strokeWidth="2"
      strokeLinecap="square"
      strokeLinejoin="miter"
      aria-hidden="true"
      className={className}
    >
      <path d="M12 3V14" />
      <path d="M7.5 10L12 14.5L16.5 10" />
      <path d="M4 16V20H20V16" />
    </svg>
  );
}

export function CheckCircleIcon({ className = "", size = 20 }: IconProps) {
  return (
    <svg
      width={size}
      height={size}
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      strokeWidth="2"
      strokeLinecap="square"
      strokeLinejoin="miter"
      aria-hidden="true"
      className={className}
    >
      <rect x="3" y="3" width="18" height="18" rx="2" />
      <path d="M7.5 12.5L10.5 15.5L16.5 9" />
    </svg>
  );
}

export function ThemeModeIcon({
  theme,
  className = "",
  size = 20,
}: IconProps & { theme: "light" | "dark" }) {
  if (theme === "dark") {
    return (
      <svg
        width={size}
        height={size}
        viewBox="0 0 24 24"
        fill="none"
        stroke="currentColor"
        strokeWidth="2"
        strokeLinecap="square"
        strokeLinejoin="miter"
        aria-hidden="true"
        className={className}
      >
        <circle cx="12" cy="12" r="4.5" />
        <path d="M12 2V4.5M12 19.5V22M2 12H4.5M19.5 12H22M4.9 4.9L6.7 6.7M17.3 17.3L19.1 19.1M19.1 4.9L17.3 6.7M6.7 17.3L4.9 19.1" />
      </svg>
    );
  }
  return (
    <svg
      width={size}
      height={size}
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      strokeWidth="2"
      strokeLinecap="square"
      strokeLinejoin="miter"
      aria-hidden="true"
      className={className}
    >
      <path d="M19 14.5A7.5 7.5 0 0 1 9.5 5A7.5 7.5 0 1 0 19 14.5Z" />
    </svg>
  );
}

export function CloseIcon({ className = "", size = 20 }: IconProps) {
  return (
    <svg
      width={size}
      height={size}
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      strokeWidth="2.2"
      strokeLinecap="square"
      strokeLinejoin="miter"
      aria-hidden="true"
      className={className}
    >
      <path d="M6 6L18 18M18 6L6 18" />
    </svg>
  );
}

export function BackArrowIcon({ className = "", size = 20 }: IconProps) {
  return (
    <svg width={size} height={size} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" aria-hidden="true" className={className}>
      <path d="M20 12H4m7-7-7 7 7 7" />
    </svg>
  );
}

export function LayersIcon({ className = "", size = 20 }: IconProps) {
  return (
    <svg
      width={size}
      height={size}
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      strokeWidth="2"
      strokeLinecap="square"
      strokeLinejoin="miter"
      aria-hidden="true"
      className={className}
    >
      <path d="M12 3L22 8.5L12 14L2 8.5L12 3Z" />
      <path d="M2 13L12 18.5L22 13" />
      <path d="M2 17L12 22L22 17" />
    </svg>
  );
}

export function SimulatorIcon({ className = "", size = 20 }: IconProps) {
  return (
    <svg
      width={size}
      height={size}
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      strokeWidth="2"
      strokeLinecap="square"
      strokeLinejoin="miter"
      aria-hidden="true"
      className={className}
    >
      <path d="M12 2L22 12L12 22L2 12L12 2Z" />
      <path d="M6.5 12H9.5L11 9L13 15L14.5 12H17.5" />
    </svg>
  );
}

export function InfoFeedIcon({ className = "", size = 20 }: IconProps) {
  return (
    <svg
      width={size}
      height={size}
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      strokeWidth="2"
      strokeLinecap="square"
      strokeLinejoin="miter"
      aria-hidden="true"
      className={className}
    >
      <rect x="3" y="4" width="18" height="16" rx="1" />
      <path d="M7 9H17M7 13H17M7 17H13" />
    </svg>
  );
}

export function VolunteerBarrierIcon({ className = "", size = 20 }: IconProps) {
  return (
    <svg
      width={size}
      height={size}
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      strokeWidth="2"
      strokeLinecap="square"
      strokeLinejoin="miter"
      aria-hidden="true"
      className={className}
    >
      <rect x="3" y="7" width="18" height="6" />
      <path d="M7 7L10 13M13 7L16 13" />
      <path d="M6 13V20M18 13V20" />
    </svg>
  );
}

export function FullscreenIcon({ className = "", size = 20 }: IconProps) {
  return (
    <svg
      width={size}
      height={size}
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      strokeWidth="2"
      strokeLinecap="square"
      strokeLinejoin="miter"
      aria-hidden="true"
      className={className}
    >
      <path d="M4 9V4H9M15 4H20V9M20 15V20H15M9 20H4V15" />
    </svg>
  );
}

export function ExitFullscreenIcon({ className = "", size = 20 }: IconProps) {
  return (
    <svg
      width={size}
      height={size}
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      strokeWidth="2"
      strokeLinecap="square"
      strokeLinejoin="miter"
      aria-hidden="true"
      className={className}
    >
      <path d="M9 4V9H4M15 4V9H20M20 15H15V20M4 15H9V20" />
    </svg>
  );
}

export function MapPanelIcon({ className = "", size = 20 }: IconProps) {
  return (
    <svg
      width={size}
      height={size}
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      strokeWidth="2"
      strokeLinecap="square"
      strokeLinejoin="miter"
      aria-hidden="true"
      className={className}
    >
      <path d="M3 6L9 4L15 6L21 4V18L15 20L9 18L3 20V6Z" />
      <path d="M9 4V18M15 6V20" />
    </svg>
  );
}

export function MenuIcon({ className = "", size = 20 }: IconProps) {
  return (
    <svg
      width={size}
      height={size}
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      strokeWidth="2"
      strokeLinecap="square"
      strokeLinejoin="miter"
      aria-hidden="true"
      className={className}
    >
      <path d="M4 7H20M4 12H20M4 17H20" />
    </svg>
  );
}

export function InfoCircleIcon({ className = "", size = 20 }: IconProps) {
  return (
    <svg
      width={size}
      height={size}
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      strokeWidth="2"
      strokeLinecap="square"
      strokeLinejoin="miter"
      aria-hidden="true"
      className={className}
    >
      <rect x="3" y="3" width="18" height="18" rx="2" />
      <path d="M12 11V17" />
      <rect x="11" y="6.5" width="2" height="2" fill="currentColor" stroke="none" />
    </svg>
  );
}
