import { baseIconProps, type IconProps } from "./types";

export function FlipHIcon({
  size = 16,
  strokeWidth = 1.8,
  filled = false,
  className,
  ...props
}: IconProps) {
  return (
    <svg {...baseIconProps(size, strokeWidth, filled)} className={className} {...props}>
      <path d="M12 3v18M8 7L4 12l4 5V7ZM16 7l4 5-4 5V7Z" />
    </svg>
  );
}
