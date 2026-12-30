import { baseIconProps, type IconProps } from "./types";

export function CornerRadiusIcon({
  size = 16,
  strokeWidth = 1.8,
  filled = false,
  className,
  ...props
}: IconProps) {
  return (
    <svg {...baseIconProps(size, strokeWidth, filled)} className={className} {...props}>
      <path d="M5 19V11a6 6 0 0 1 6-6h8" /><circle cx="11" cy="11" r="1.5" />
    </svg>
  );
}
