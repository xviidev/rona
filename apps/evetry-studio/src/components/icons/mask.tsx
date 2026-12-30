import { baseIconProps, type IconProps } from "./types";

export function MaskIcon({
  size = 16,
  strokeWidth = 1.8,
  filled = false,
  className,
  ...props
}: IconProps) {
  return (
    <svg {...baseIconProps(size, strokeWidth, filled)} className={className} {...props}>
      <rect x="3" y="4" width="18" height="16" rx="2" /><circle cx="12" cy="12" r="4" />
    </svg>
  );
}
