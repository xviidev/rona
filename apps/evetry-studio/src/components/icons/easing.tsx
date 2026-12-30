import { baseIconProps, type IconProps } from "./types";

export function EasingIcon({
  size = 16,
  strokeWidth = 1.8,
  filled = false,
  className,
  ...props
}: IconProps) {
  return (
    <svg {...baseIconProps(size, strokeWidth, filled)} className={className} {...props}>
      <path d="M4 19c5 0 4-14 16-14" /><circle cx="4" cy="19" r="1.5" /><circle cx="20" cy="5" r="1.5" />
    </svg>
  );
}
