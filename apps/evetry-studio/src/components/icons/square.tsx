import { baseIconProps, type IconProps } from "./types";

export function SquareIcon({
  size = 16,
  strokeWidth = 1.8,
  filled = false,
  className,
  ...props
}: IconProps) {
  return (
    <svg {...baseIconProps(size, strokeWidth, filled)} className={className} {...props}>
      <rect x="4" y="4" width="16" height="16" rx="2" />
    </svg>
  );
}
