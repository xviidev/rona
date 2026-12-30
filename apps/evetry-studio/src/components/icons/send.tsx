import { baseIconProps, type IconProps } from "./types";

export function SendIcon({
  size = 16,
  strokeWidth = 1.8,
  filled = false,
  className,
  ...props
}: IconProps) {
  return (
    <svg {...baseIconProps(size, strokeWidth, filled)} className={className} {...props}>
      <path d="M21 3L10 14M21 3l-7 18-4-7-7-4 18-7Z" />
    </svg>
  );
}
