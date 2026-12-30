import { baseIconProps, type IconProps } from "./types";

export function ImageIcon({
  size = 16,
  strokeWidth = 1.8,
  filled = false,
  className,
  ...props
}: IconProps) {
  return (
    <svg {...baseIconProps(size, strokeWidth, filled)} className={className} {...props}>
      <rect x="3" y="4" width="18" height="16" rx="2" /><circle cx="8.5" cy="9.5" r="1.5" /><path d="M21 15l-4.5-4.5a1 1 0 0 0-1.4 0L7 19" />
    </svg>
  );
}
