//! Typed wrappers for evaluating the part: Measure's
//! distance between two elements, the bodies' mass properties, and
//! their sections across a span.

use crate::client::KernelClient;
use crate::error::KernelError;
use cad_core::ids::ObjectName;
use cad_protocol::attachments::TessellatedShape;
use cad_protocol::evaluate::{
    DISTANCE, DistanceParams, DistanceResult, INTERFERENCE_MESH, INTERFERENCES,
    InterferenceMeshParams, InterferencesParams, InterferencesResult, MASS_PROPERTIES,
    MassPropertiesParams, MassPropertiesResult, PERFORMANCE, PerformanceParams, PerformanceResult,
    SECTION_FACES, SECTIONS, SectionFacesParams, SectionFacesResult, SectionsParams,
    SectionsResult,
};
use cad_protocol::methods::shape::TessellateResult;

impl KernelClient {
    /// The part's geometry as numbers, as JSON: the geometry tests compare
    /// it as such.
    pub async fn part_geometry(
        &self,
        params: cad_protocol::geometry::GeometryParams,
    ) -> Result<serde_json::Value, KernelError> {
        self.call_typed(cad_protocol::geometry::GEOMETRY, params)
            .await
    }

    pub async fn shape_distance(
        &self,
        params: DistanceParams,
    ) -> Result<DistanceResult, KernelError> {
        self.call_typed(DISTANCE, params).await
    }

    /// Which of the part's bodies, or of the assembly's components, overlap,
    /// touch or come near.
    pub async fn part_interferences(
        &self,
        params: InterferencesParams,
    ) -> Result<InterferencesResult, KernelError> {
        self.call_typed(INTERFERENCES, params).await
    }

    /// What two of them share, meshed.
    pub async fn part_interference_mesh(
        &self,
        params: InterferenceMeshParams,
    ) -> Result<TessellatedShape, KernelError> {
        let reply = self.call(INTERFERENCE_MESH, &params).await?;
        let mut result: TessellateResult = reply.parse()?;
        if result.attachments.is_empty() {
            result.attachments = reply.attachment_metas.clone();
        }
        Ok(TessellatedShape::decode(result, &reply.attachments)?)
    }

    /// A section's cut faces, meshed, and what could not be cut.
    pub async fn part_section_faces(
        &self,
        params: SectionFacesParams,
    ) -> Result<(TessellatedShape, Vec<ObjectName>), KernelError> {
        let reply = self.call(SECTION_FACES, &params).await?;
        let mut result: SectionFacesResult = reply.parse()?;
        if result.mesh.attachments.is_empty() {
            result.mesh.attachments = reply.attachment_metas.clone();
        }
        let shape = TessellatedShape::decode(result.mesh, &reply.attachments)?;
        Ok((shape, result.failed))
    }

    /// The part rebuilt whole apart, each object timed (Part Performance).
    pub async fn part_performance(
        &self,
        params: PerformanceParams,
    ) -> Result<PerformanceResult, KernelError> {
        self.call_typed(PERFORMANCE, params).await
    }

    pub async fn part_mass_properties(
        &self,
        params: MassPropertiesParams,
    ) -> Result<MassPropertiesResult, KernelError> {
        self.call_typed(MASS_PROPERTIES, params).await
    }

    /// Bodies cut across a span.
    pub async fn part_sections(
        &self,
        params: SectionsParams,
    ) -> Result<SectionsResult, KernelError> {
        self.call_typed(SECTIONS, params).await
    }
}
