import { createContext, useContext, type ReactNode } from "react";
import {
  Button as AriaButton,
  Dialog as AriaDialog,
  Heading,
  Modal,
  ModalOverlay,
} from "react-aria-components";
import { cn } from "@/lib/utils";

interface DialogCtxValue {
  open: boolean;
  onOpenChange?: (open: boolean) => void;
}

const DialogCtx = createContext<DialogCtxValue>({ open: false });

export function Dialog({
  open = false,
  onOpenChange,
  children,
}: {
  open?: boolean;
  onOpenChange?: (open: boolean) => void;
  children: ReactNode;
}) {
  return (
    <DialogCtx.Provider value={{ open, onOpenChange }}>{children}</DialogCtx.Provider>
  );
}

export function DialogTrigger({
  className,
  children,
}: {
  className?: string;
  children: ReactNode;
}) {
  const { onOpenChange } = useContext(DialogCtx);
  return (
    <AriaButton
      onPress={() => onOpenChange?.(true)}
      className={cn("cursor-pointer outline-none", className)}
    >
      {children}
    </AriaButton>
  );
}

export function DialogClose({
  className,
  children,
  title,
  disabled,
}: {
  className?: string;
  children: ReactNode;
  title?: string;
  disabled?: boolean;
}) {
  const { onOpenChange } = useContext(DialogCtx);
  return (
    <AriaButton
      isDisabled={disabled}
      onPress={() => onOpenChange?.(false)}
      aria-label={title ?? "Tutup"}
      className={cn("cursor-pointer outline-none", className)}
      {...(title ? ({ title } as Record<string, unknown>) : {})}
    >
      {children}
    </AriaButton>
  );
}

export function DialogContent({
  className,
  children,
}: {
  className?: string;
  children: ReactNode;
}) {
  const { open, onOpenChange } = useContext(DialogCtx);
  return (
    <ModalOverlay
      isOpen={open}
      onOpenChange={(isOpen) => onOpenChange?.(isOpen)}
      isDismissable
      className="fixed inset-0 z-50 flex items-center justify-center bg-black/70 p-4 backdrop-blur-[3px]"
    >
      <Modal
        className={cn(
          "w-[380px] max-w-[92vw] rounded-[10px] border border-[#26262e] bg-[#141418] text-[#f4f4f5] shadow-[0_24px_64px_rgba(0,0,0,0.75)] outline-none",
          className
        )}
      >
        <AriaDialog className="outline-none">{children}</AriaDialog>
      </Modal>
    </ModalOverlay>
  );
}

export function DialogHeader({ children }: { children: ReactNode }) {
  return (
    <div className="flex items-center justify-between border-b border-[#1f1f25] px-4 py-3">
      {children}
    </div>
  );
}

export function DialogTitle({ children }: { children: ReactNode }) {
  return (
    <Heading slot="title" className="text-[13px] font-medium tracking-[-0.01em] text-[#f4f4f5]">
      {children}
    </Heading>
  );
}

export function DialogFooter({ children }: { children: ReactNode }) {
  return (
    <div className="flex items-center justify-end gap-2 border-t border-[#1f1f25] px-4 py-2.5">
      {children}
    </div>
  );
}
