import { baseIconProps, type IconProps } from "./types";

export function ScaleIcon({
  size = 16,
  strokeWidth = 1.8,
  filled = false,
  className,
  ...props
}: IconProps) {
  return (
    <svg {...baseIconProps(size, strokeWidth, filled)} className={className} {...props}>
      <rect x="3" y="13" width="8" height="8" rx="1.5" /><path d="M11 3h10v10M13 11l8-8" />
    </svg>
  );
}
