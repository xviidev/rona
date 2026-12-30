import { baseIconProps, type IconProps } from "./types";

export function FlipVIcon({
  size = 16,
  strokeWidth = 1.8,
  filled = false,
  className,
  ...props
}: IconProps) {
  return (
    <svg {...baseIconProps(size, strokeWidth, filled)} className={className} {...props}>
      <path d="M3 12h18M7 8l5-4 5 4H7ZM7 16l5 4 5-4H7Z" />
    </svg>
  );
}
