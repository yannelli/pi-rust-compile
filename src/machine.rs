//! Per-module instruction buffer. No source bytes, absolute pointers, disk cache or RWX pages.
use crate::runtime::{Frame, Helper, Instruction};
use dynasmrt::{
    AssemblyOffset, DynamicLabel, DynasmApi, DynasmLabelApi, VecAssembler, cache_control, dynasm,
    mmap::{ExecutableBuffer, MutableBuffer},
};

#[cfg(target_arch = "aarch64")]
type Assembler = VecAssembler<dynasmrt::aarch64::Aarch64Relocation>;
#[cfg(not(target_arch = "aarch64"))]
type Assembler = VecAssembler<dynasmrt::x64::X64Relocation>;

pub(crate) struct Binary {
    code: ExecutableBuffer,
    entries: Vec<AssemblyOffset>,
    helpers: Vec<Helper>,
}

impl Binary {
    pub fn build(handlers: &[Vec<Instruction>]) -> Option<Self> {
        if !cfg!(any(target_arch = "x86_64", target_arch = "aarch64")) {
            return None;
        }
        let mut asm = Assembler::new(0);
        let mut helpers = Vec::new();
        let mut entries = Vec::new();
        for body in handlers {
            entries.push(asm.offset());
            enter(&mut asm);
            let exit = asm.new_dynamic_label();
            emit(&mut asm, body, &mut helpers, exit)?;
            asm.dynamic_label(exit);
            leave(&mut asm);
        }
        let bytes = asm.finalize().ok()?;
        let mut page = MutableBuffer::new(bytes.len()).ok()?;
        page.set_len(bytes.len());
        page.copy_from_slice(&bytes);
        cache_control::synchronize_icache(&page);
        Some(Self {
            code: page.make_exec().ok()?,
            entries,
            helpers,
        })
    }

    pub fn bytes(&self) -> &[u8] {
        &self.code
    }

    pub fn invoke(&self, handler: usize, frame: &mut Frame<'_>) -> Option<()> {
        let offset = *self.entries.get(handler)?;
        cache_control::prepare_for_execution(&self.code);
        type Entry = extern "C" fn(&mut Frame<'_>, *const Helper);
        // SAFETY: private entry offsets point only to enter(). Both emitters preserve
        // the C ABI and can only call in-bounds slots of the immutable helper table.
        // All branches target generated labels. The RX mapping lives for this call.
        let run = unsafe { std::mem::transmute::<*const u8, Entry>(self.code.ptr(offset)) };
        run(frame, self.helpers.as_ptr());
        Some(())
    }
}

fn emit(
    asm: &mut Assembler,
    body: &[Instruction],
    helpers: &mut Vec<Helper>,
    exit: DynamicLabel,
) -> Option<()> {
    for instruction in body {
        match instruction {
            Instruction::Call(helper, arg) => {
                let slot = helpers.len();
                if slot >= 4096 {
                    return None;
                }
                helpers.push(*helper);
                call(asm, slot as u32, *arg);
            }
            Instruction::If(yes, no) => {
                let otherwise = asm.new_dynamic_label();
                let end = asm.new_dynamic_label();
                branch(asm, otherwise, true);
                emit(asm, yes, helpers, exit)?;
                branch(asm, end, false);
                asm.dynamic_label(otherwise);
                emit(asm, no, helpers, exit)?;
                asm.dynamic_label(end);
            }
            Instruction::Return => branch(asm, exit, false),
        }
    }
    Some(())
}

#[cfg(target_arch = "aarch64")]
fn enter(a: &mut Assembler) {
    dynasm!(a ; .arch aarch64
        ; stp x19, x20, [sp, #-32]!
        ; str x30, [sp, #16]
        ; mov x19, x0
        ; mov x20, x1
    );
}
#[cfg(target_arch = "aarch64")]
fn call(a: &mut Assembler, slot: u32, arg: u16) {
    dynasm!(a ; .arch aarch64
        ; mov x0, x19
        ; movz w1, #u32::from(arg)
        ; ldr x16, [x20, #slot * 8]
        ; blr x16
    );
}
#[cfg(target_arch = "aarch64")]
fn branch(a: &mut Assembler, label: DynamicLabel, conditional: bool) {
    if conditional {
        dynasm!(a ; .arch aarch64 ; cbz w0, =>label);
    } else {
        dynasm!(a ; .arch aarch64 ; b =>label);
    }
}
#[cfg(target_arch = "aarch64")]
fn leave(a: &mut Assembler) {
    dynasm!(a ; .arch aarch64 ; ldr x30, [sp, #16] ; ldp x19, x20, [sp], #32 ; ret);
}

// Keep 16-byte call alignment and the Windows ABI's 32-byte home space.
#[cfg(not(target_arch = "aarch64"))]
fn enter(a: &mut Assembler) {
    dynasm!(a ; .arch x64 ; push rbx ; push r12 ; sub rsp, 40);
    if cfg!(windows) {
        dynasm!(a ; .arch x64 ; mov rbx, rcx ; mov r12, rdx);
    } else {
        dynasm!(a ; .arch x64 ; mov rbx, rdi ; mov r12, rsi);
    }
}
#[cfg(not(target_arch = "aarch64"))]
fn call(a: &mut Assembler, slot: u32, arg: u16) {
    if cfg!(windows) {
        dynasm!(a ; .arch x64 ; mov rcx, rbx ; mov edx, i32::from(arg));
    } else {
        dynasm!(a ; .arch x64 ; mov rdi, rbx ; mov esi, i32::from(arg));
    }
    dynasm!(a ; .arch x64 ; call QWORD [r12 + (slot * 8) as i32]);
}
#[cfg(not(target_arch = "aarch64"))]
fn branch(a: &mut Assembler, label: DynamicLabel, conditional: bool) {
    if conditional {
        dynasm!(a ; .arch x64 ; test eax, eax ; jz =>label);
    } else {
        dynasm!(a ; .arch x64 ; jmp =>label);
    }
}
#[cfg(not(target_arch = "aarch64"))]
fn leave(a: &mut Assembler) {
    dynasm!(a ; .arch x64 ; add rsp, 40 ; pop r12 ; pop rbx ; ret);
}
