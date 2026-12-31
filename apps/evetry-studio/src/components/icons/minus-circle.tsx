import { baseIconProps, type IconProps } from "./types";

export function MinusCircleIcon({
  size = 16,
  strokeWidth = 1.8,
  filled = false,
  className,
  ...props
}: IconProps) {
  return (
    <svg {...baseIconProps(size, strokeWidth, filled)} className={className} {...props}>
      <path d="M16 12H8" />
      <circle cx="12" cy="12" r="10" />
    </svg>
  );
}
