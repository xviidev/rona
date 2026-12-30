import { baseIconProps, type IconProps } from "./types";

export function AlignIcon({
  size = 16,
  strokeWidth = 1.8,
  filled = false,
  className,
  ...props
}: IconProps) {
  return (
    <svg {...baseIconProps(size, strokeWidth, filled)} className={className} {...props}>
      <path d="M4 6h16M4 12h10M4 18h14" />
    </svg>
  );
}
