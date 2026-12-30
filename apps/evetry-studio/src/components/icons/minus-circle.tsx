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
      <circle cx="12" cy="12" r="9" /><path d="M8 12h8" />
    </svg>
  );
}
