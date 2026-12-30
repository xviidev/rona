import { baseIconProps, type IconProps } from "./types";

export function SnapIcon({
  size = 16,
  strokeWidth = 1.8,
  filled = false,
  className,
  ...props
}: IconProps) {
  return (
    <svg {...baseIconProps(size, strokeWidth, filled)} className={className} {...props}>
      <path d="M6 4v7a6 6 0 0 0 12 0V4M6 8h4M14 8h4" /><path d="M6 4h4v4H6V4ZM14 4h4v4h-4V4Z" />
    </svg>
  );
}
