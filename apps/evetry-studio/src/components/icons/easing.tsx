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
      <path d="M21 4C11.0535 4 12.9465 20 3 20" />
    </svg>
  );
}
