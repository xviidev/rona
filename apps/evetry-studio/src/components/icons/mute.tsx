import { baseIconProps, type IconProps } from "./types";

export function MuteIcon({
  size = 16,
  strokeWidth = 1.8,
  filled = false,
  className,
  ...props
}: IconProps) {
  return (
    <svg {...baseIconProps(size, strokeWidth, filled)} className={className} {...props}>
      <path d="M11 5L6 9H3v6h3l5 4V5Z" /><path d="M16 9l5 6M21 9l-5 6" />
    </svg>
  );
}
