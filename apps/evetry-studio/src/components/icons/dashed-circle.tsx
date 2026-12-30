import { baseIconProps, type IconProps } from "./types";

export function DashedCircleIcon({
  size = 16,
  strokeWidth = 1.8,
  filled = false,
  className,
  ...props
}: IconProps) {
  return (
    <svg {...baseIconProps(size, strokeWidth, filled)} className={className} {...props}>
      <circle cx="12" cy="12" r="8.5" strokeDasharray="3.2 3.2" />
    </svg>
  );
}
