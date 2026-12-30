import { baseIconProps, type IconProps } from "./types";

export function PenToolIcon({
  size = 16,
  strokeWidth = 1.8,
  filled = false,
  className,
  ...props
}: IconProps) {
  return (
    <svg {...baseIconProps(size, strokeWidth, filled)} className={className} {...props}>
      <path d="M12 19l7-7-3-8-10 4-4 10 10 1Z" /><path d="M12 19l-5-5M18 13l2-2M3 21l5-5" /><circle cx="12" cy="12" r="1.5" />
    </svg>
  );
}
