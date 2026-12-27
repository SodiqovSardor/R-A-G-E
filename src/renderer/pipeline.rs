use ash::{Device, vk};

use crate::core::shader_path;
use crate::renderer::buffers::Vertex;
use crate::renderer::hud::HudVertex;
use crate::renderer::swapchain::DEPTH_FORMAT;

pub const PUSH_CONSTANT_SIZE: u32 = 112;
pub const HUD_PUSH_CONSTANT_SIZE: u32 = 8;

fn read_spv(file_name: &str) -> Vec<u32> {
    let path = shader_path(file_name);
    let bytes = std::fs::read(&path).unwrap_or_else(|e| {
        panic!(
            "Failed to read {}: {e}. Run ./build_shaders.sh first.",
            path.display()
        )
    });
    assert!(
        bytes.len() % 4 == 0,
        "SPIR-V size must be a multiple of 4 bytes"
    );
    bytes
        .chunks_exact(4)
        .map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]]))
        .collect()
}

pub struct Pipeline {
    pub render_pass: vk::RenderPass,
    pub layout: vk::PipelineLayout,
    pub opaque: vk::Pipeline,
    pub double_sided: vk::Pipeline,
    pub blend: vk::Pipeline,
    pub blend_double_sided: vk::Pipeline,
    pub hud: vk::Pipeline,
    pub scene_set_layout: vk::DescriptorSetLayout,
    pub texture_set_layout: vk::DescriptorSetLayout,
    pub hud_layout: vk::PipelineLayout,
    pub hud_font_set_layout: vk::DescriptorSetLayout,
}

impl Pipeline {
    pub unsafe fn new(device: &Device, color_format: vk::Format) -> Self {
        unsafe {
            let scene_binding = vk::DescriptorSetLayoutBinding::default()
                .binding(0)
                .descriptor_type(vk::DescriptorType::UNIFORM_BUFFER)
                .descriptor_count(1)
                .stage_flags(vk::ShaderStageFlags::VERTEX | vk::ShaderStageFlags::FRAGMENT);
            let scene_bindings = [scene_binding];
            let scene_layout_info =
                vk::DescriptorSetLayoutCreateInfo::default().bindings(&scene_bindings);
            let scene_set_layout = device
                .create_descriptor_set_layout(&scene_layout_info, None)
                .expect("Failed to create scene descriptor set layout");

            let texture_binding = vk::DescriptorSetLayoutBinding::default()
                .binding(0)
                .descriptor_type(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
                .descriptor_count(1)
                .stage_flags(vk::ShaderStageFlags::FRAGMENT);
            let texture_bindings = [texture_binding];
            let texture_layout_info =
                vk::DescriptorSetLayoutCreateInfo::default().bindings(&texture_bindings);
            let texture_set_layout = device
                .create_descriptor_set_layout(&texture_layout_info, None)
                .expect("Failed to create texture descriptor set layout");

            let hud_font_binding = vk::DescriptorSetLayoutBinding::default()
                .binding(0)
                .descriptor_type(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
                .descriptor_count(1)
                .stage_flags(vk::ShaderStageFlags::FRAGMENT);
            let hud_font_bindings = [hud_font_binding];
            let hud_font_layout_info =
                vk::DescriptorSetLayoutCreateInfo::default().bindings(&hud_font_bindings);
            let hud_font_set_layout = device
                .create_descriptor_set_layout(&hud_font_layout_info, None)
                .expect("Failed to create HUD font descriptor set layout");

            let vert_code = read_spv("standard.vert.spv");
            let frag_code = read_spv("standard.frag.spv");

            let vert_info = vk::ShaderModuleCreateInfo::default().code(&vert_code);
            let frag_info = vk::ShaderModuleCreateInfo::default().code(&frag_code);
            let vert_module = device.create_shader_module(&vert_info, None).unwrap();
            let frag_module = device.create_shader_module(&frag_info, None).unwrap();

            let stages = [
                vk::PipelineShaderStageCreateInfo::default()
                    .stage(vk::ShaderStageFlags::VERTEX)
                    .module(vert_module)
                    .name(c"main"),
                vk::PipelineShaderStageCreateInfo::default()
                    .stage(vk::ShaderStageFlags::FRAGMENT)
                    .module(frag_module)
                    .name(c"main"),
            ];

            let binding = Vertex::binding_description();
            let attributes = Vertex::attribute_descriptions();
            let vertex_input = vk::PipelineVertexInputStateCreateInfo::default()
                .vertex_binding_descriptions(std::slice::from_ref(&binding))
                .vertex_attribute_descriptions(&attributes);

            let input_assembly = vk::PipelineInputAssemblyStateCreateInfo::default()
                .topology(vk::PrimitiveTopology::TRIANGLE_LIST);

            let viewport_state = vk::PipelineViewportStateCreateInfo::default()
                .viewport_count(1)
                .scissor_count(1);

            let multisampling = vk::PipelineMultisampleStateCreateInfo::default()
                .rasterization_samples(vk::SampleCountFlags::TYPE_1);

            let depth_stencil_opaque = vk::PipelineDepthStencilStateCreateInfo::default()
                .depth_test_enable(true)
                .depth_write_enable(true)
                .depth_compare_op(vk::CompareOp::LESS)
                .min_depth_bounds(0.0)
                .max_depth_bounds(1.0);
            let depth_stencil_blend = vk::PipelineDepthStencilStateCreateInfo::default()
                .depth_test_enable(true)
                .depth_write_enable(false)
                .depth_compare_op(vk::CompareOp::LESS)
                .min_depth_bounds(0.0)
                .max_depth_bounds(1.0);

            let color_write_mask = vk::ColorComponentFlags::R
                | vk::ColorComponentFlags::G
                | vk::ColorComponentFlags::B
                | vk::ColorComponentFlags::A;
            let opaque_attachment = vk::PipelineColorBlendAttachmentState::default()
                .color_write_mask(color_write_mask)
                .blend_enable(false);
            let opaque_blending = vk::PipelineColorBlendStateCreateInfo::default()
                .attachments(std::slice::from_ref(&opaque_attachment));
            let blend_attachment = vk::PipelineColorBlendAttachmentState::default()
                .color_write_mask(color_write_mask)
                .blend_enable(true)
                .src_color_blend_factor(vk::BlendFactor::SRC_ALPHA)
                .dst_color_blend_factor(vk::BlendFactor::ONE_MINUS_SRC_ALPHA)
                .color_blend_op(vk::BlendOp::ADD)
                .src_alpha_blend_factor(vk::BlendFactor::ONE)
                .dst_alpha_blend_factor(vk::BlendFactor::ONE_MINUS_SRC_ALPHA)
                .alpha_blend_op(vk::BlendOp::ADD);
            let blend_blending = vk::PipelineColorBlendStateCreateInfo::default()
                .attachments(std::slice::from_ref(&blend_attachment));

            let dynamic_states = [vk::DynamicState::VIEWPORT, vk::DynamicState::SCISSOR];
            let dynamic_state =
                vk::PipelineDynamicStateCreateInfo::default().dynamic_states(&dynamic_states);

            let push_constant_range = vk::PushConstantRange::default()
                .stage_flags(vk::ShaderStageFlags::VERTEX | vk::ShaderStageFlags::FRAGMENT)
                .offset(0)
                .size(PUSH_CONSTANT_SIZE);
            let set_layouts = [scene_set_layout, texture_set_layout];
            let layout_info = vk::PipelineLayoutCreateInfo::default()
                .set_layouts(&set_layouts)
                .push_constant_ranges(std::slice::from_ref(&push_constant_range));
            let layout = device
                .create_pipeline_layout(&layout_info, None)
                .expect("Failed to create pipeline layout");

            let color_attachment_desc = vk::AttachmentDescription::default()
                .format(color_format)
                .samples(vk::SampleCountFlags::TYPE_1)
                .load_op(vk::AttachmentLoadOp::CLEAR)
                .store_op(vk::AttachmentStoreOp::STORE)
                .stencil_load_op(vk::AttachmentLoadOp::DONT_CARE)
                .stencil_store_op(vk::AttachmentStoreOp::DONT_CARE)
                .initial_layout(vk::ImageLayout::UNDEFINED)
                .final_layout(vk::ImageLayout::PRESENT_SRC_KHR);

            let depth_attachment_desc = vk::AttachmentDescription::default()
                .format(DEPTH_FORMAT)
                .samples(vk::SampleCountFlags::TYPE_1)
                .load_op(vk::AttachmentLoadOp::CLEAR)
                .store_op(vk::AttachmentStoreOp::DONT_CARE)
                .stencil_load_op(vk::AttachmentLoadOp::DONT_CARE)
                .stencil_store_op(vk::AttachmentStoreOp::DONT_CARE)
                .initial_layout(vk::ImageLayout::UNDEFINED)
                .final_layout(vk::ImageLayout::DEPTH_STENCIL_ATTACHMENT_OPTIMAL);

            let attachments = [color_attachment_desc, depth_attachment_desc];

            let color_ref = vk::AttachmentReference::default()
                .attachment(0)
                .layout(vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL);
            let depth_ref = vk::AttachmentReference::default()
                .attachment(1)
                .layout(vk::ImageLayout::DEPTH_STENCIL_ATTACHMENT_OPTIMAL);

            let subpass = vk::SubpassDescription::default()
                .pipeline_bind_point(vk::PipelineBindPoint::GRAPHICS)
                .color_attachments(std::slice::from_ref(&color_ref))
                .depth_stencil_attachment(&depth_ref);

            let dependency = vk::SubpassDependency::default()
                .src_subpass(vk::SUBPASS_EXTERNAL)
                .dst_subpass(0)
                .src_stage_mask(
                    vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT
                        | vk::PipelineStageFlags::EARLY_FRAGMENT_TESTS,
                )
                .dst_stage_mask(
                    vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT
                        | vk::PipelineStageFlags::EARLY_FRAGMENT_TESTS,
                )
                .dst_access_mask(
                    vk::AccessFlags::COLOR_ATTACHMENT_WRITE
                        | vk::AccessFlags::DEPTH_STENCIL_ATTACHMENT_WRITE,
                );

            let render_pass_info = vk::RenderPassCreateInfo::default()
                .attachments(&attachments)
                .subpasses(std::slice::from_ref(&subpass))
                .dependencies(std::slice::from_ref(&dependency));
            let render_pass = device
                .create_render_pass(&render_pass_info, None)
                .expect("Failed to create render pass");

            let make_pipeline = |cull_mode: vk::CullModeFlags,
                                 depth_stencil: &vk::PipelineDepthStencilStateCreateInfo,
                                 color_blending: &vk::PipelineColorBlendStateCreateInfo| {
                let rasterization = vk::PipelineRasterizationStateCreateInfo::default()
                    .polygon_mode(vk::PolygonMode::FILL)
                    .cull_mode(cull_mode)
                    .front_face(vk::FrontFace::COUNTER_CLOCKWISE)
                    .line_width(1.0);
                let pipeline_info = vk::GraphicsPipelineCreateInfo::default()
                    .stages(&stages)
                    .vertex_input_state(&vertex_input)
                    .input_assembly_state(&input_assembly)
                    .viewport_state(&viewport_state)
                    .rasterization_state(&rasterization)
                    .multisample_state(&multisampling)
                    .depth_stencil_state(depth_stencil)
                    .color_blend_state(color_blending)
                    .dynamic_state(&dynamic_state)
                    .layout(layout)
                    .render_pass(render_pass)
                    .subpass(0);
                device
                    .create_graphics_pipelines(
                        vk::PipelineCache::null(),
                        &[pipeline_info],
                        None,
                    )
                    .unwrap_or_else(|(_, err)| {
                        panic!("Failed to create graphics pipeline: {err:?}")
                    })[0]
            };

            let opaque = make_pipeline(
                vk::CullModeFlags::BACK,
                &depth_stencil_opaque,
                &opaque_blending,
            );
            let double_sided = make_pipeline(
                vk::CullModeFlags::NONE,
                &depth_stencil_opaque,
                &opaque_blending,
            );
            let blend = make_pipeline(
                vk::CullModeFlags::BACK,
                &depth_stencil_blend,
                &blend_blending,
            );
            let blend_double_sided = make_pipeline(
                vk::CullModeFlags::NONE,
                &depth_stencil_blend,
                &blend_blending,
            );

            device.destroy_shader_module(vert_module, None);
            device.destroy_shader_module(frag_module, None);

            let hud_vert_code = read_spv("hud.vert.spv");
            let hud_frag_code = read_spv("hud.frag.spv");
            let hud_vert_info = vk::ShaderModuleCreateInfo::default().code(&hud_vert_code);
            let hud_frag_info = vk::ShaderModuleCreateInfo::default().code(&hud_frag_code);
            let hud_vert_module = device.create_shader_module(&hud_vert_info, None).unwrap();
            let hud_frag_module = device.create_shader_module(&hud_frag_info, None).unwrap();
            let hud_stages = [
                vk::PipelineShaderStageCreateInfo::default()
                    .stage(vk::ShaderStageFlags::VERTEX)
                    .module(hud_vert_module)
                    .name(c"main"),
                vk::PipelineShaderStageCreateInfo::default()
                    .stage(vk::ShaderStageFlags::FRAGMENT)
                    .module(hud_frag_module)
                    .name(c"main"),
            ];

            let hud_binding = HudVertex::binding_description();
            let hud_attributes = HudVertex::attribute_descriptions();
            let hud_vertex_input = vk::PipelineVertexInputStateCreateInfo::default()
                .vertex_binding_descriptions(std::slice::from_ref(&hud_binding))
                .vertex_attribute_descriptions(&hud_attributes);
            let hud_input_assembly = vk::PipelineInputAssemblyStateCreateInfo::default()
                .topology(vk::PrimitiveTopology::TRIANGLE_LIST);
            let hud_depth_stencil = vk::PipelineDepthStencilStateCreateInfo::default()
                .depth_test_enable(false)
                .depth_write_enable(false)
                .depth_compare_op(vk::CompareOp::ALWAYS)
                .min_depth_bounds(0.0)
                .max_depth_bounds(1.0);
            let hud_rasterization = vk::PipelineRasterizationStateCreateInfo::default()
                .polygon_mode(vk::PolygonMode::FILL)
                .cull_mode(vk::CullModeFlags::NONE)
                .front_face(vk::FrontFace::COUNTER_CLOCKWISE)
                .line_width(1.0);
            let hud_push_range = vk::PushConstantRange::default()
                .stage_flags(vk::ShaderStageFlags::VERTEX)
                .offset(0)
                .size(HUD_PUSH_CONSTANT_SIZE);
            let hud_set_layouts = [hud_font_set_layout];
            let hud_layout_info = vk::PipelineLayoutCreateInfo::default()
                .set_layouts(&hud_set_layouts)
                .push_constant_ranges(std::slice::from_ref(&hud_push_range));
            let hud_layout = device
                .create_pipeline_layout(&hud_layout_info, None)
                .expect("Failed to create HUD pipeline layout");

            let hud_pipeline_info = vk::GraphicsPipelineCreateInfo::default()
                .stages(&hud_stages)
                .vertex_input_state(&hud_vertex_input)
                .input_assembly_state(&hud_input_assembly)
                .viewport_state(&viewport_state)
                .rasterization_state(&hud_rasterization)
                .multisample_state(&multisampling)
                .depth_stencil_state(&hud_depth_stencil)
                .color_blend_state(&blend_blending)
                .dynamic_state(&dynamic_state)
                .layout(hud_layout)
                .render_pass(render_pass)
                .subpass(0);
            let hud = device
                .create_graphics_pipelines(
                    vk::PipelineCache::null(),
                    &[hud_pipeline_info],
                    None,
                )
                .unwrap_or_else(|(_, err)| {
                    panic!("Failed to create HUD graphics pipeline: {err:?}")
                })[0];
            device.destroy_shader_module(hud_vert_module, None);
            device.destroy_shader_module(hud_frag_module, None);

            Self {
                render_pass,
                layout,
                opaque,
                double_sided,
                blend,
                blend_double_sided,
                hud,
                scene_set_layout,
                texture_set_layout,
                hud_layout,
                hud_font_set_layout,
            }
        }
    }

    pub unsafe fn destroy(&self, device: &Device) {
        unsafe {
            device.destroy_pipeline(self.opaque, None);
            device.destroy_pipeline(self.double_sided, None);
            device.destroy_pipeline(self.blend, None);
            device.destroy_pipeline(self.blend_double_sided, None);
            device.destroy_pipeline(self.hud, None);
            device.destroy_pipeline_layout(self.hud_layout, None);
            device.destroy_descriptor_set_layout(self.hud_font_set_layout, None);
            device.destroy_pipeline_layout(self.layout, None);
            device.destroy_descriptor_set_layout(self.scene_set_layout, None);
            device.destroy_descriptor_set_layout(self.texture_set_layout, None);
            device.destroy_render_pass(self.render_pass, None);
        }
    }
}
