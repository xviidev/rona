import { baseIconProps, type IconProps } from "./types";

export function MorphIcon({
  size = 16,
  strokeWidth = 1.8,
  filled = false,
  className,
  ...props
}: IconProps) {
  return (
    <svg {...baseIconProps(size, strokeWidth, filled)} className={className} {...props}>
      <path d="M4 18c4-12 12-12 16 0" /><circle cx="4" cy="18" r="2" /><circle cx="20" cy="18" r="2" /><path d="M12 9V5" /><circle cx="12" cy="4" r="1.5" />
    </svg>
  );
}
