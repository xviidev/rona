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
      <circle cx="19" cy="4" r="2" />
      <circle cx="5" cy="20" r="2" />
      <path d="M5 18C5 10 10 4 17 4" />
    </svg>
  );
}
