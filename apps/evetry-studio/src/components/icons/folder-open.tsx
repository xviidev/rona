import { baseIconProps, type IconProps } from "./types";

export function FolderOpenIcon({
  size = 16,
  strokeWidth = 1.8,
  filled = false,
  className,
  ...props
}: IconProps) {
  return (
    <svg {...baseIconProps(size, strokeWidth, filled)} className={className} {...props}>
      <path d="M3 7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v1H6.5L3 18V7Z" /><path d="M3 19l2.8-8H21l-2.5 8H3Z" />
    </svg>
  );
}
